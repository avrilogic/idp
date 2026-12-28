import { timestampDate } from '@bufbuild/protobuf/wkt';
import { dayAndTime } from '../format.js';
import { Level, Needed, Somebody_Kind, type Action, type Effect, type FromHere, type Grant, type Holder, type HolderRights, type ProgramRights, type Role, type Shift, type Somebody, type Stay, type Through } from '../gen/idp/v1/rights_pb.js';

/** How many people are named one by one. */
const NAMED = 10;

/** What a change does, in one line: `Bob and Cleo` `can now` `Write pages, Manage people`. */
export interface Line {
	kind: 'more' | 'less' | 'weaker' | 'same';
	who: string;
	does: string;
	actions: Action[];
}
export interface InProgram {
	id: string;
	name: string;
	lines: Line[];
}

export const joined = (all: string[]): string => (all.length < 2 ? (all[0] ?? '') : `${all.slice(0, -1).join(', ')} and ${all.at(-1)}`);

/** Whom something concerns, in names; ten at most, then a number. */
export function whom(people: Somebody[]): string {
	const of = (kind: Somebody_Kind) => people.filter((p) => p.kind === kind);
	const named = [Somebody_Kind.PERSON, Somebody_Kind.PROGRAM];
	const names = people.flatMap((p) => (named.includes(p.kind) ? p.name : p.kind === Somebody_Kind.SUSPENDED ? `${p.name} (suspended)` : []));
	const more = names.length - NAMED;
	const said = more > 1 ? [...names.slice(0, NAMED), `${more} others`] : names;
	const invited = of(Somebody_Kind.INVITED).length;
	if (invited) said.push(invited === 1 ? 'one person who is invited' : `${invited} people who are invited`);
	if (of(Somebody_Kind.NEWCOMER).length) said.push('whoever opens an account from now on');
	return joined(said);
}

/** One person: they are named in singular, and all others in plural. */
const one = (people: Somebody[]) => people.length === 1;

const key = (p: Somebody) => `${p.kind} ${p.id}`;

type Who = Pick<Shift, 'action' | 'people'>;

/** Turned around: by action who, into who does which. Those with the same actions stand together. */
function byPeople(shifts: Who[]): { people: Somebody[]; actions: Action[] }[] {
	const each = new Map<string, { who: Somebody; actions: Action[] }>();
	for (const { action, people } of shifts) {
		for (const who of people) {
			const known = each.get(key(who)) ?? { who, actions: [] };
			known.actions.push(action!);
			each.set(key(who), known);
		}
	}
	const groups = new Map<string, { people: Somebody[]; actions: Action[] }>();
	for (const { who, actions } of each.values()) {
		const same = actions.map((a) => a.name).join();
		const group = groups.get(same) ?? { people: [], actions };
		group.people.push(who);
		groups.set(same, group);
	}
	return [...groups.values()];
}

/** The strongest first. */
const strongest = (actions: Action[]) => [...actions].sort((a, b) => b.level - a.level);

/** Who can read something from now on, and is a program: what it fetches, it can show to others (T64). */
const readers = (shifts: Shift[]): Somebody[] => {
	const all = shifts.filter((s) => s.action?.level === Level.READ).flatMap((s) => s.people);
	return [...new Map(all.filter((p) => p.kind === Somebody_Kind.PROGRAM).map((p) => [p.id, p])).values()];
};

/** What is different after a change, program by program. `here`: the one whose page this is. */
export function told(effect: Effect | undefined, here = ''): InProgram[] {
	return (effect?.programs ?? []).map((p) => {
		const lines: Line[] = [];
		const say = (kind: Line['kind'], who: Somebody[], does: string, actions: Action[] = []) =>
			who.length && lines.push({ kind, who: whom(who), does, actions: strongest(actions) });
		say('more', p.letIn, 'may use it from now on');
		for (const { people, actions } of byPeople(p.gains)) say('more', people, 'can now', actions);
		for (const { name } of readers(p.gains)) {
			lines.push({ kind: 'weaker', who: `Whoever may use ${name}`, does: `may see there what it reads ${p.programId === here ? 'here' : `in ${p.programName}`}`, actions: [] });
		}
		for (const { people, actions } of byPeople(p.longer)) say('more', people, 'can do this for longer', actions);
		for (const { people, actions } of byPeople(p.freer)) say('more', people, 'can do this in more cases', actions);
		for (const { action, people } of p.noLongerManage) say('weaker', people, 'can do this, and it does not count as managing any more', [action!]);
		for (const { action, people } of p.noLongerInPerson) say('weaker', people, 'can do this, from now on also with a key', [action!]);
		for (const { people, actions } of byPeople(p.loses)) say('less', people, 'can no longer', actions);
		for (const { people, actions } of byPeople(p.stricter)) say('less', people, 'can do this in fewer cases', actions);
		for (const { people, actions } of byPeople(p.shorter)) say('less', people, 'can do this for a shorter time', actions);
		say('less', p.shutOut, one(p.shutOut) ? 'may not use it any more, and is signed out there' : 'may not use it any more, and are signed out there');
		if (p.nobodyManages) lines.push({ kind: 'weaker', who: 'Nobody', does: 'can manage anything there any more', actions: [] });
		return { id: p.programId, name: p.programName, lines };
	});
}

/** What the administrator who makes a change could do no more at once. */
export function fromHere(all: FromHere[]): InProgram[] {
	const ways: Partial<Record<Needed, string>> = {
		[Needed.AGAIN]: 'can do this only after signing in there once more',
		[Needed.SECOND_FACTOR]: 'can do this only after signing in there with a second factor',
		[Needed.PASSKEY]: 'can do this only after signing in there with a passkey'
	};
	const programs = new Map<string, InProgram>();
	for (const { programId: id, programName: name, needs, actions } of all) {
		const known = programs.get(id) ?? { id, name, lines: [] };
		known.lines.push({ kind: 'weaker', who: 'You', does: ways[needs] ?? 'can no longer do this from where you are now', actions: strongest(actions) });
		programs.set(id, known);
	}
	return [...programs.values()];
}

const day = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
export const untilText = (until: Through['until']): string => (until ? `until ${day.format(timestampDate(until))}` : '');

/** When a program last used a role; nobody notes that of people. */
export const usedText = (at: Through['usedAt']): string => (at ? `last used: ${dayAndTime(timestampDate(at))}` : 'not used yet');

/** By what somebody has a role. */
export function byWhat(holder: Holder | undefined, groups: Map<string, string>): string {
	switch (holder?.who.case) {
		case 'groupId':
			return `through ${groups.get(holder.who.value) ?? 'a group'}`;
		case 'everybody':
			return 'as everybody';
		case 'accountId':
			return 'given to them';
		case 'programId':
			return 'given to it';
		default:
			return 'as everybody who may use it';
	}
}

/** Through what somebody may use a program at all. */
export const letIn = (holders: Holder[], groups: Map<string, string>): string =>
	// A group can let in for itself, and by a role.
	joined([...new Set(holders.map((h) => (h.who.case === 'accountId' || h.who.case === 'programId' ? 'by name' : byWhat(h, groups))))]);

export const through = (t: Through, groups: Map<string, string>): string => `${t.title}, ${byWhat(t.holder, groups)}`;

/** What a program is in others: `Reader in Field Notes and Editor in Wiki`. */
export const elsewhere = (all: HolderRights[]): string => joined(all.map((p) => `${joined(p.roles.map((r) => r.title))} in ${p.programName}`));

/** What people can do anyway, by something else that they have. */
export function kept(stays: Stay[], groups: Map<string, string>): Line[] {
	const by = new Map<string, { shifts: Map<string, Who>; text: string }>();
	for (const { who, action, by: t } of stays) {
		const text = [through(t!, groups), untilText(t!.until)].filter(Boolean).join(', ');
		const known = by.get(text) ?? { text, shifts: new Map() };
		const shift = known.shifts.get(action!.name) ?? { action, people: [] };
		shift.people.push(who!);
		known.shifts.set(action!.name, shift);
		by.set(text, known);
	}
	return [...by.values()].flatMap(({ shifts, text }) =>
		byPeople([...shifts.values()]).map(({ people, actions }): Line => ({ kind: 'same', who: whom(people), does: `can do this anyway (${text})`, actions: strongest(actions) }))
	);
}

/** The roles that a line of the map stands for in a program: those given to it, or what comes with being let in. */
export function rolesOf(rights: ProgramRights | undefined, is: (holder: Holder) => boolean): Role[] {
	if (!rights) return [];
	const given = new Set(rights.grants.filter((g) => is(g.holder!)).map((g) => g.role));
	const has = rights.roles.filter((r) => given.has(r.id));
	return has.length ? has : rights.roles.filter((r) => r.everyone);
}

/** As short as a stop on the map needs it: the last one stands for most. */
export const shortly = (roles: Role[]): string => (roles.length ? roles.at(-1)!.title + (roles.length > 1 ? ` +${roles.length - 1}` : '') : '');

export const levels = [
	[Level.READ, 'Read'],
	[Level.CHANGE, 'Change'],
	[Level.MANAGE, 'Manage']
] as const;

/** Actions that came after an administrator chose those of a role. */
export const cameSince = (role: Role, rights: ProgramRights): Action[] =>
	role.own ? rights.actions.filter((a) => !a.gone && a.cameWith > role.madeWith && !role.actions.includes(a.name)) : [];

/** Grants of roles that end within these days. */
export function endingSoon(grants: Grant[], days: number, now = new Date()): Grant[] {
	const last = now.getTime() + days * 86_400_000;
	return grants.filter((g) => g.until && timestampDate(g.until).getTime() <= last);
}
