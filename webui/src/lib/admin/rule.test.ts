import { create } from '@bufbuild/protobuf';
import * as v from 'valibot';
import { expect, it } from 'vitest';
import { ObeysSchema, RuleSchema } from '../gen/idp/v1/rights_pb.js';
import { emptyRule, fromRule, obeys, reach, sentence, toRule } from './rule.js';
import { rule as schema, type RuleForm } from './schema.js';

const [family, bob, home, office] = ['1', '2', '3', '4'].map((n) => `00000000-0000-0000-0000-00000000000${n}`) as [string, string, string, string];
const names = {
	groups: new Map([[family, 'Family']]),
	people: new Map([[bob, 'Bob']]),
	programs: new Map([
		['notes', 'Field Notes'],
		['lab', 'KataLab']
	]),
	networks: new Map([
		[home, 'Home'],
		[office, 'Office']
	]),
	actions: new Map([['notes page.edit', 'Write pages']])
};
const form = (f: Partial<RuleForm>): RuleForm => ({ ...emptyRule, name: 'Managing from home', ...f });
const said = (f: Partial<RuleForm>) => sentence(toRule('', form(f)), names);
const all = { group: () => true, person: () => true, program: () => true, action: () => true };

it('says a rule as a sentence', () => {
	expect(said({ networks: [home], with: 'passkey' })).toBe('Nobody can manage anything in any program, unless from Home, or signed in with a passkey.');
	expect(said({ networks: [home, office], lately: true })).toBe('Nobody can manage anything in any program, unless from Home or Office, or signed in within the last 15 minutes.');
	expect(said({ who: 'these', groups: [family], people: [bob], what: 'change', where: 'some', programs: ['notes', 'lab'] })).toBe(
		'Family and Bob cannot change or manage anything in Field Notes or KataLab, ever.'
	);
	expect(said({ who: 'keys', what: 'actions', program: 'notes', actions: ['page.edit'], networks: [home] })).toBe('No key, no agent and no program can do “Write pages” in Field Notes, unless from Home.');
	expect(said({ who: 'these', what: 'actions' })).toBe('Those you choose cannot do what you choose in the programs you choose, ever.');
	expect(said({ networks: [bob] })).toContain('unless from a network that is gone');
});

it('comes back into the form as it was, without what is gone', () => {
	const some: Partial<RuleForm>[] = [
		{ networks: [home], with: 'second_factor', lately: true },
		{ who: 'these', groups: [family], people: [bob], what: 'read', where: 'some', programs: ['notes', 'lab'] },
		{ who: 'keys', what: 'actions', program: 'notes', actions: ['page.edit'] }
	];
	for (const f of some.map(form)) expect(fromRule(create(RuleSchema, toRule('r', f)), all)).toEqual(f);
	const old = create(RuleSchema, toRule('r', form(some[1]!)));
	const now = fromRule(old, { ...all, group: () => false, program: (id) => id === 'lab' });
	expect([now.groups, now.people, now.programs]).toEqual([[], [bob], ['lab']]);
	// What the form does not show is not sent.
	const call = toRule('r', form({ who: 'keys', groups: [family], with: 'passkey', lately: true, programs: ['notes'] }));
	expect([call.these, call.with, call.lately, call.programIds]).toEqual([[], 0, false, []]);
});

it('asks for what is missing', () => {
	const wrong = (f: Partial<RuleForm>) => v.safeParse(schema, form(f)).issues?.map((i) => `${i.path?.[0]?.key}: ${i.message}`) ?? [];
	expect(wrong({})).toEqual([]);
	expect(wrong({ name: ' ', who: 'these' })).toEqual(['name: The name is missing.', 'groups: Choose at least one group or person.']);
	expect(wrong({ where: 'some' })).toEqual(['programs: Choose at least one program.']);
	expect(wrong({ what: 'actions', where: 'some' })).toEqual(['program: Choose the program.']);
	expect(wrong({ what: 'actions', program: 'notes' })).toEqual(['actions: Choose at least one action.']);
});

it('says where a rule holds', () => {
	const program = (programId: string, how: object) => create(ObeysSchema, { programId, connected: true, ...how });
	const programs = [program('notes', { holds: true, knowsWhere: true }), program('lab', { compares: true }), program('old', { connected: false })];
	const at = (f: Partial<RuleForm>) => {
		const { text, blind } = reach(create(RuleSchema, toRule('r', form(f))), programs);
		return [text, ...blind.map((p) => p.programId)];
	};
	expect(at({})).toEqual(['Holds in 1 of 2 programs']);
	expect(at({ networks: [home] })).toEqual(['Holds in 1 of 2 programs', 'lab']);
	expect(at({ where: 'some', programs: ['notes'], networks: [home] })).toEqual(['Holds in 1 of 1 program']);
	expect(at({ where: 'some', programs: ['old'] })).toEqual(['No program follows it yet']);
	expect(programs.map((p) => obeys(p).good)).toEqual([true, false, false]);
});
