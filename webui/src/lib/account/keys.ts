// What a key may do, as the forms hold it: one line for each thing that is
// chosen. "notes @read" is a level in the program notes, "notes page.edit" one
// action beside it.
import { timestampDate, timestampFromDate, type Timestamp } from '@bufbuild/protobuf/wkt';
import { endOf } from '../admin/schema.js';
import { onDay, short } from '../format.js';
import type { Key, KeyAction, KeyLimit } from '../gen/idp/v1/agent_pb.js';
import { Level } from '../gen/idp/v1/rights_pb.js';

export const levels = [
	['read', 'Only look'],
	['change', 'Look and change'],
	['some', 'Only what I choose']
] as const;
type LevelName = (typeof levels)[number][0];
const LEVELS: Record<LevelName, Level> = { read: Level.READ, change: Level.CHANGE, some: Level.UNSPECIFIED };
const nameOf = (level: Level): LevelName => levels.find(([name]) => LEVELS[name] === level)?.[0] ?? 'some';

const at = (program: string) => `${program} @`;
const of = (may: string[], program: string) => may.filter((m) => m.startsWith(`${program} `));

/** The programs in which it may do something, in the order in which they were chosen. */
export const programsOf = (may: string[]): string[] => may.flatMap((m) => (m.includes(' @') ? m.split(' @')[0]! : []));

export const levelOf = (may: string[], program: string): LevelName | undefined => of(may, program).find((m) => m.startsWith(at(program)))?.slice(at(program).length) as LevelName | undefined;
export const actionsOf = (may: string[], program: string): string[] => of(may, program).flatMap((m) => (m.startsWith(at(program)) ? [] : m.slice(program.length + 1)));

/** With another level in a program, which may be new; undefined: nothing there any more. */
export function withLevel(may: string[], program: string, level?: string): string[] {
	if (!level) return may.filter((m) => !m.startsWith(`${program} `));
	const now = at(program) + level;
	return levelOf(may, program) ? may.map((m) => (m.startsWith(at(program)) ? now : m)) : [...may, now];
}
export const withActions = (may: string[], program: string, actions: string[]): string[] => [
	...may.filter((m) => !m.startsWith(`${program} `) || m.startsWith(at(program))),
	...actions.map((a) => `${program} ${a}`)
];

export const toLimits = (may: string[]): Pick<KeyLimit, 'programId' | 'level' | 'actions'>[] =>
	programsOf(may).map((programId) => ({ programId, level: LEVELS[levelOf(may, programId)!], actions: actionsOf(may, programId) }));
export const fromLimits = (limits: KeyLimit[]): string[] =>
	limits.flatMap((l) => [at(l.programId) + nameOf(l.level), ...l.actions.map((a) => `${l.programId} ${a}`)]);

/** What a level brings by itself, and what has to be chosen beside it. */
export function split(actions: KeyAction[], level: LevelName | undefined): { covered: KeyAction[]; beside: KeyAction[] } {
	const covers = (a: KeyAction) => level !== undefined && a.level !== Level.UNSPECIFIED && a.level <= LEVELS[level];
	return { covered: actions.filter(covers), beside: actions.filter((a) => !covers(a)) };
}

/** What a program and its actions are called. */
export interface Named {
	name: string;
	actions: Pick<KeyAction, 'name' | 'title'>[];
}

/** What it may do in one program, in a few words. */
export function words({ level, actions }: Pick<KeyLimit, 'level' | 'actions'>, known: Named['actions'] = []): string {
	const said = { [Level.READ]: actions.length ? 'look' : 'only look', [Level.CHANGE]: 'look and change', [Level.MANAGE]: '', [Level.UNSPECIFIED]: '' }[level];
	const titles = actions.map((name) => `“${known.find((a) => a.name === name)?.title ?? name}”`);
	const few = titles.length > 2 ? `${titles.length} chosen things` : titles.join(' and ');
	return [said, few].filter(Boolean).join(', and ');
}
/** The same for all programs of a key. */
export const everywhere = (key: Key, programs: Map<string, Named>): string =>
	key.limits
		.map((l) => {
			const program = programs.get(l.programId);
			return `${program?.name ?? l.programId}: ${words(l, program?.actions)}`;
		})
		.join('. ');

/** How long a key lasts, in days. The connection of an app always has an end. */
const spans = [
	['7', 'For a week'],
	['30', 'For a month'],
	['90', 'For three months'],
	['365', 'For a year'],
	['date', 'Until a day…']
] as const;
export const spansFor = (app: boolean, now?: Timestamp): (readonly [string, string])[] => [
	...(now ? [['same', `Until ${onDay(now)}, as before`] as const] : []),
	...spans,
	...(app ? [] : [['never', 'No end'] as const])
];
/** When it ends. `before`: what "as before" means. */
export function untilOf(form: { until: string; day: string }, before?: Timestamp): Timestamp | undefined {
	if (form.until === 'same') return before;
	const end = endOf(form);
	return end && timestampFromDate(end);
}

/** When it was used last, anywhere. */
export function lastUsed(key: Key): Date | undefined {
	const all = key.limits.flatMap((l) => (l.usedAt ? timestampDate(l.usedAt).getTime() : []));
	return all.length ? new Date(Math.max(...all)) : undefined;
}

/** A key in the list of its owner: what it may do, until when, whether it is used. */
export function about(k: Key, programs: Map<string, Named>): string {
	const used = lastUsed(k);
	return [
		k.app && `An app, from ${k.app}`,
		everywhere(k, programs) || 'It has no program any more',
		k.ended ? `Ended on ${onDay(k.until)}` : k.until ? `Until ${onDay(k.until)}` : 'No end',
		k.oldSecretUntil && 'The old secret works, too, for a day',
		used ? `Last used ${short(used)}` : 'Not used yet'
	]
		.filter(Boolean)
		.join('. ');
}
