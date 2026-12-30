import { create } from '@bufbuild/protobuf';
import { expect, it } from 'vitest';
import { ClearingUp, OpenDeletionsSchema } from '../gen/idp/v1/deletion_pb.js';
import { GetHealthResponseSchema, HealthState } from '../gen/idp/v1/health_pb.js';
import { AskingSchema } from '../gen/idp/v1/pairing_pb.js';
import { GroupSchema, PersonSchema } from '../gen/idp/v1/people_pb.js';
import { ProgramSchema } from '../gen/idp/v1/program_pb.js';
import { ProgramRightsSchema } from '../gen/idp/v1/rights_pb.js';
import { accessPlan, MOST_STATIONS, whoMay } from './access.js';
import { stateOf } from './state.js';

const health = (states: Record<string, HealthState>) =>
	create(GetHealthResponseSchema, { items: Object.entries(states).map(([name, state]) => ({ name, state, count: 1n })) });
const program = (id: string, access: { everybody?: boolean; groupIds?: string[]; peopleIds?: string[] }) =>
	create(ProgramSchema, { id, settings: { name: id.toUpperCase() }, access });
const [ada, eve] = [true, true].map((admin, i) => create(PersonSchema, { id: `p${i}`, admin }));
const { GOOD, LATE, OFF } = HealthState;

it('says that all is well, and nothing else', () => {
	const s = stateOf(health({ backup: GOOD, mail: GOOD }), [ada!, eve!], false, [program('a', { everybody: true })]);
	expect(s).toMatchObject({ good: true, title: 'Everything works', todos: [], watched: ['on', 'on'] });
});

it('counts what does not work, but not advice', () => {
	const s = stateOf(health({ backup: OFF, journal: OFF, mail: LATE }), [ada!], false, [program('a', {})]);
	expect(s.title).toBe('Two things need you');
	expect(s.watched).toEqual(['off', 'off', 'low']);
	expect(s.todos.map((t) => [t.title, t.urgent])).toEqual([
		['Backup: not set up', true],
		['Mail: 1 letter waits', true],
		['Only one administrator', false],
		['Nobody may use A', false]
	]);
	// With more people than are shown, nobody knows how many administrators there are.
	expect(stateOf(health({}), [ada!], true, []).todos).toEqual([]);
});

it('says that a program asks, and never its code', () => {
	const asks = create(AskingSchema, { name: 'Field Notes', host: 'notes.example.org' });
	const s = stateOf(health({ mail: GOOD }), [ada!, eve!], false, [], undefined, [asks]);
	expect(s).toMatchObject({ good: true, todos: [{ title: '“Field Notes” asks to be connected', href: '/admin/connect' }] });
});

it('says where something may be left of people who are gone', () => {
	const now = BigInt(Math.floor(Date.now() / 1000));
	const open = (programId: string, clearingUp: ClearingUp, days: number, n = 1n) =>
		create(OpenDeletionsSchema, { programId, clearingUp, count: n, accounts: [{ id: 'x', goneAt: { seconds: now - BigInt(days * 86400) } }] });
	const at = (...all: ReturnType<typeof open>[]) =>
		stateOf(health({ mail: GOOD }), [ada!, eve!], false, [program('a', { everybody: true })], undefined, [], all).todos.map((t) => [t.title, t.href]);
	expect(at(open('a', ClearingUp.SAID, 0))).toEqual([]);
	expect(at(open('a', ClearingUp.SAID, 2, 3n), open('b', ClearingUp.NOT_HEARD, 0))).toEqual([
		['A may still have 3 deleted accounts', '/admin/programs/a#deleted'],
		['b may still have 1 deleted account', '/admin/programs/b#deleted']
	]);
});

const [family, club] = ['family', 'club'].map((id) => create(GroupSchema, { id, name: id, members: 2n }));

it('draws who may use what', () => {
	const programs = [program('a', { peopleIds: ['p0'] }), program('b', { everybody: true, groupIds: ['family'] }), program('c', { groupIds: ['family'], peopleIds: ['p0'] })];
	const { lines, stations, fits } = accessPlan(programs, [family!, club!]);
	expect(stations.map((s) => s.id)).toEqual(['b', 'c', 'a']);
	expect(lines.map((l) => [l.name, l.stops, l.end])).toEqual([
		['Everybody', [true, false, false], 0],
		['family', [true, true, false], 1],
		['club', [false, false, false], -1],
		['Single people', [false, true, true], 2]
	]);
	expect(fits).toBe(true);
	expect(accessPlan(Array.from({ length: MOST_STATIONS + 1 }, (_, i) => program(`p${i}`, {})), []).fits).toBe(false);
});

it('has a line for programs that work for themselves, and does not take them for people', () => {
	const programs = [program('a', {}), program('b', { everybody: true })];
	const grants = [{ role: 'reader', holder: { who: { case: 'programId', value: 'b' } } }] as const;
	const its = create(ProgramRightsSchema, { programId: 'a', version: 1n, roles: [{ id: 'reader', title: 'Reader' }], grants: [...grants] });
	const { lines } = accessPlan(programs, [], [its]);
	expect(lines.map((l) => [l.kind, l.stops, l.as])).toEqual([
		['everybody', [false, true], ['', '']],
		['programs', [true, false], ['Reader', '']]
	]);
	const s = stateOf(health({}), [ada!, eve!], false, programs, { rights: [its], names: new Map() });
	expect(s.todos.map((t) => t.title)).toEqual(['Nobody may use A']);
});

it('names who may use a program', () => {
	const names = new Map([['family', 'Family']]);
	expect(whoMay(program('a', { groupIds: ['family'], peopleIds: ['p0', 'p1'] }).access, names)).toEqual(['Family', '2 people']);
	expect(whoMay(program('a', { everybody: true }).access, names)).toEqual(['Everybody']);
	expect(whoMay(program('a', {}).access, names)).toEqual([]);
});
