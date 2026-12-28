import type { Group } from '../gen/idp/v1/people_pb.js';
import type { Access, Program } from '../gen/idp/v1/program_pb.js';
import type { Holder, ProgramRights } from '../gen/idp/v1/rights_pb.js';
import { rolesOf, shortly } from './effect.js';

/** More would not be a map any more; the list by program has them all. */
export const MOST_LINES = 9;
export const MOST_STATIONS = 8;

export interface AccessLine {
	kind: 'everybody' | 'group' | 'single' | 'programs';
	/** Of the group; empty for the others. */
	id: string;
	name: string;
	note: string;
	/** By station: whether it stops there. */
	stops: boolean[];
	/** By station: as what it lets in; empty where the program has no roles. */
	as: string[];
	/** The last station it stops at; -1 if there is none. */
	end: number;
}
export interface AccessPlan {
	lines: AccessLine[];
	stations: Program[];
	fits: boolean;
}

export const count = (n: number | bigint, one: string, many: string): string => `${n} ${Number(n) === 1 ? one : many}`;

type Way = Omit<AccessLine, 'stops' | 'as' | 'end'> & { lets: (a: Access) => boolean; /** Whether a role was given to it. */ has: (h: Holder) => boolean };

/**
 * Who may use what: every group is a line, every program a station. Everybody,
 * single people and programs that work for themselves are lines only if a
 * program lets them in. Programs with many ways in come first, so that lines end
 * early. A role lets in, too.
 */
export function accessPlan(programs: Program[], groups: Group[], rights: ProgramRights[] = []): AccessPlan {
	const roles = new Map(rights.filter((r) => r.version).map((r) => [r.programId, r]));
	const ways: Way[] = [
		{ kind: 'everybody', id: '', name: 'Everybody', note: 'with an account', lets: (a) => a.everybody, has: (h) => h.who.case === 'everybody' },
		...groups.map(({ id, name, members }): Way => ({ kind: 'group', id, name, note: count(members, 'person', 'people'), lets: (a) => a.groupIds.includes(id), has: (h) => h.who.case === 'groupId' && h.who.value === id })),
		{ kind: 'single', id: '', name: 'Single people', note: 'named one by one', lets: (a) => !a.everybody && a.peopleIds.length > 0, has: (h) => h.who.case === 'accountId' },
		{ kind: 'programs', id: '', name: 'Programs', note: 'for themselves', lets: () => false, has: (h) => h.who.case === 'programId' }
	];
	const stops = (w: Way, p: Program) => (!!p.access && w.lets(p.access)) || !!roles.get(p.id)?.grants.some((g) => w.has(g.holder!));
	const open = (p: Program) => ways.filter((w) => stops(w, p)).length;
	const stations = [...programs].sort((a, b) => open(b) - open(a));
	const lines = ways
		.map((w) => {
			const { kind, id, name, note } = w;
			const here = stations.map((p) => stops(w, p));
			const as = stations.map((p, i) => (here[i] ? shortly(rolesOf(roles.get(p.id), w.has)) : ''));
			return { kind, id, name, note, stops: here, as, end: here.lastIndexOf(true) };
		})
		.filter((l) => l.kind === 'group' || l.end >= 0);
	return { lines, stations, fits: lines.length <= MOST_LINES && stations.length <= MOST_STATIONS };
}

/** Who may use a program, in names; empty if nobody may. */
export function whoMay(access: Access | undefined, groups: Map<string, string>): string[] {
	if (!access) return [];
	const named = access.groupIds.flatMap((id) => groups.get(id) ?? []);
	if (access.everybody) return ['Everybody', ...named];
	return access.peopleIds.length ? [...named, count(access.peopleIds.length, 'person', 'people')] : named;
}
