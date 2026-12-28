import { create } from '@bufbuild/protobuf';
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { expect, it } from 'vitest';
import {
	ActionSchema,
	EffectSchema,
	FromHereSchema,
	GrantSchema,
	HolderRightsSchema,
	HolderSchema,
	Level,
	Needed,
	ProgramRightsSchema,
	RoleSchema,
	SomebodySchema,
	Somebody_Kind,
	StaySchema,
	type Holder
} from '../gen/idp/v1/rights_pb.js';
import { cameSince, elsewhere, endingSoon, fromHere, kept, letIn, rolesOf, shortly, told, whom } from './effect.js';
import { fromHolder, person as personOf, program, read, toHolder } from './holder.js';

const person = (name: string, kind = Somebody_Kind.PERSON) => create(SomebodySchema, { kind, id: name.toLowerCase(), name });
const [bob, cleo, dan] = ['Bob', 'Cleo', 'Dan'].map((n) => person(n));
const write = create(ActionSchema, { name: 'page.edit', title: 'Write pages', level: Level.CHANGE });
const manage = create(ActionSchema, { name: 'people.manage', title: 'Manage people', level: Level.MANAGE });
const family = new Map([['f', 'Family']]);
const said = (lines: { who: string; does: string; actions: { title: string }[] }[]) =>
	lines.map((l) => [l.who, l.does, ...l.actions.map((a) => a.title)].join(' | '));

it('puts together who gets the same', () => {
	const effect = create(EffectSchema, {
		programs: [
			{
				programId: 'notes',
				programName: 'Field Notes',
				letIn: [bob!],
				gains: [
					{ action: write, people: [bob!, cleo!, dan!] },
					{ action: manage, people: [bob!, cleo!] }
				]
			}
		]
	});
	const [notes] = told(effect);
	expect(notes!.name).toBe('Field Notes');
	expect(said(notes!.lines)).toEqual([
		'Bob | may use it from now on',
		'Bob and Cleo | can now | Manage people | Write pages',
		'Dan | can now | Write pages'
	]);
});

it('says what goes, and what protects itself less', () => {
	const programs = [{ loses: [{ action: write, people: [bob!] }], shorter: [{ action: manage, people: [bob!] }], shutOut: [bob!, cleo!], noLongerInPerson: [{ action: manage, people: [dan!] }] }];
	expect(said(told(create(EffectSchema, { programs }))[0]!.lines)).toEqual([
		'Dan | can do this, from now on also with a key | Manage people',
		'Bob | can no longer | Write pages',
		'Bob | can do this for a shorter time | Manage people',
		'Bob and Cleo | may not use it any more, and are signed out there'
	]);
	expect(told(undefined)).toEqual([]);
});

it('names ten people, and counts the others', () => {
	const many = Array.from({ length: 13 }, (_, i) => person(`P${i}`));
	expect(whom(many)).toMatch(/P9 and 3 others$/);
	// One more is as short as "1 other".
	expect(whom(many.slice(0, 11))).toMatch(/P9 and P10$/);
	const others = [person('Eve', Somebody_Kind.SUSPENDED), person('', Somebody_Kind.INVITED), person('', Somebody_Kind.NEWCOMER)];
	expect(whom(others)).toBe('Eve (suspended), one person who is invited and whoever opens an account from now on');
});

it('says by what somebody can do it anyway', () => {
	const by = { title: 'Editor', holder: { who: { case: 'groupId', value: 'f' } } } as const;
	const stays = [write, manage].map((action) => create(StaySchema, { who: bob!, action, by }));
	expect(said(kept(stays, family))).toEqual(['Bob | can do this anyway (Editor, through Family) | Manage people | Write pages']);
});

const digest = create(SomebodySchema, { kind: Somebody_Kind.PROGRAM, id: 'digest', name: 'Digest' });
const itself = { who: { case: 'programId', value: 'digest' } } as Holder;

it('says that others may see what a program reads (specs/016, US1.2)', () => {
	const see = create(ActionSchema, { name: 'page.read', title: 'Read pages', level: Level.READ });
	const effect = (gains: object[]) => create(EffectSchema, { programs: [{ programId: 'notes', programName: 'Field Notes', gains }] });
	const both = effect([{ action: see, people: [digest] }, { action: write, people: [digest, bob!] }]);
	const sentence = 'Whoever may use Digest | may see there what it reads';
	expect(said(told(both, 'notes')[0]!.lines)).toEqual(['Digest | can now | Write pages | Read pages', 'Bob | can now | Write pages', `${sentence} here`]);
	expect(said(told(both)[0]!.lines)).toContain(`${sentence} in Field Notes`);
	// Whoever only brings something shows nothing, and people are no program.
	expect(told(effect([{ action: write, people: [digest] }, { action: see, people: [bob!] }]))[0]!.lines).toHaveLength(2);
});

it('says what a program is, and by what', () => {
	expect(letIn([itself], family)).toBe('by name');
	const by = { title: 'Reader', holder: itself };
	expect(said(kept([create(StaySchema, { who: digest, action: write, by })], family))).toEqual(['Digest | can do this anyway (Reader, given to it) | Write pages']);
	const roles = (programName: string, ...titles: string[]) => create(HolderRightsSchema, { programName, roles: titles.map((title) => ({ title })) });
	expect(elsewhere([roles('Field Notes', 'Reader', 'Night shift'), roles('Wiki', 'Editor')])).toBe('Reader and Night shift in Field Notes and Editor in Wiki');
});

it('writes who has a role into an address and back', () => {
	const bob = personOf('00000000-0000-0000-0000-000000000002');
	for (const text of ['all', bob, program('field-notes.2')]) expect(fromHolder(create(HolderSchema, toHolder(text)))).toBe(text);
	expect(['program:', 'program:A b', 'person:2', 'somebody'].map((t) => read(t).kind)).toEqual(['none', 'none', 'none', 'none']);
});

const rights = create(ProgramRightsSchema, {
	version: 3n,
	actions: [write, manage, create(ActionSchema, { name: 'new', cameWith: 3n }), create(ActionSchema, { name: 'old', cameWith: 3n, gone: true })],
	roles: [
		{ id: 'reader', title: 'Reader', everyone: true },
		{ id: 'editor', title: 'Editor' },
		{ id: 'admin', title: 'Administrator' },
		{ id: 'own:1', title: 'Night shift', own: true, madeWith: 2n, actions: ['page.edit'] }
	],
	grants: [
		{ role: 'admin', holder: { who: { case: 'groupId', value: 'f' } } },
		{ role: 'editor', holder: { who: { case: 'groupId', value: 'f' } } }
	]
});

it('says on the map as what somebody is let in', () => {
	const group = (id: string) => (h: Holder) => h.who.case === 'groupId' && h.who.value === id;
	expect(shortly(rolesOf(rights, group('f')))).toBe('Administrator +1');
	expect(shortly(rolesOf(rights, group('g')))).toBe('Reader');
	expect(shortly(rolesOf(undefined, group('f')))).toBe('');
});

it('counts what an own role has not seen (US7.2)', () => {
	expect(rights.roles.map((r) => cameSince(r, rights).map((a) => a.name))).toEqual([[], [], [], ['new']]);
});

it('knows what ends soon', () => {
	const now = new Date('2026-12-25T12:00:00Z');
	const until = (hours: number) => create(GrantSchema, { until: timestampFromDate(new Date(now.getTime() + hours * 3_600_000)) });
	const all = [until(1), until(71), until(73), create(GrantSchema, {})];
	expect(endingSoon(all, 3, now)).toEqual(all.slice(0, 2));
});

it('says what a rule does', () => {
	const programs = [{ programId: 'notes', freer: [{ action: write, people: [cleo!] }], stricter: [{ action: manage, people: [bob!, dan!] }], nobodyManages: true }];
	expect(said(told(create(EffectSchema, { programs }))[0]!.lines)).toEqual([
		'Cleo | can do this in more cases | Write pages',
		'Bob and Dan | can do this in fewer cases | Manage people',
		'Nobody | can manage anything there any more'
	]);
	const mine = fromHere([
		create(FromHereSchema, { programId: 'notes', programName: 'Field Notes', actions: [write, manage], needs: Needed.PASSKEY }),
		create(FromHereSchema, { programId: 'notes', programName: 'Field Notes', actions: [manage] })
	]);
	expect(mine.map((p) => p.name)).toEqual(['Field Notes']);
	expect(said(mine[0]!.lines)).toEqual([
		'You | can do this only after signing in there with a passkey | Manage people | Write pages',
		'You | can no longer do this from where you are now | Manage people'
	]);
});
