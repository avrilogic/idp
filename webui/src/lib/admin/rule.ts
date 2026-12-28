import type { MessageInitShape } from '@bufbuild/protobuf';
import { Level, Needed, Rule_Who, type Condition, type ListRulesResponse, type Obeys, type Rule, type RuleSchema } from '../gen/idp/v1/rights_pb.js';
import { fromHolder, group, person, read, toHolder } from './holder.js';
import type { RuleForm } from './schema.js';

/** What things are called, by id. */
export interface Names {
	groups: Map<string, string>;
	people: Map<string, string>;
	programs: Map<string, string>;
	networks: Map<string, string>;
	/** The titles of actions, by `<program> <action>`. */
	actions?: Map<string, string>;
}

type AnyRule = MessageInitShape<typeof RuleSchema>;

const either = (all: string[]): string => (all.length < 2 ? (all[0] ?? '') : `${all.slice(0, -1).join(', ')} or ${all.at(-1)}`);
const both = (all: string[]): string => (all.length < 2 ? (all[0] ?? '') : `${all.slice(0, -1).join(', ')} and ${all.at(-1)}`);

/** How somebody has to sign in. */
export function signedIn(needed: Needed | undefined): string {
	switch (needed) {
		case Needed.AGAIN:
			return 'signed in within the last 15 minutes';
		case Needed.SECOND_FACTOR:
			return 'signed in with a second factor';
		case Needed.PASSKEY:
			return 'signed in with a passkey';
		default:
			return '';
	}
}

/** One way around a rule. */
export function condition({ is }: Condition, networks: Map<string, string>): string {
	switch (is.case) {
		case 'networkId':
			return `from ${networks.get(is.value) ?? 'a network that is gone'}`;
		case 'with':
			return signedIn(is.value);
		case 'lately':
			return signedIn(Needed.AGAIN);
		default:
			return 'something this page does not know';
	}
}

/** The ways around a rule; none: there is no way. */
function ways(rule: AnyRule, networks: Map<string, string>): string[] {
	const from = (rule.networkIds ?? []).map((id) => networks.get(id) ?? 'a network that is gone');
	return [from.length ? `from ${either(from)}` : '', signedIn(rule.with), rule.lately ? signedIn(Needed.AGAIN) : ''].filter(Boolean);
}

/** A rule as the sentence that it is. */
export function sentence(rule: AnyRule, names: Names): string {
	const these = (rule.these ?? []).map((h) => {
		const { kind, id } = read(fromHolder(h as never));
		return (kind === 'group' ? names.groups : names.people).get(id) ?? 'somebody who is gone';
	});
	const who =
		rule.who === Rule_Who.EVERYBODY
			? 'Nobody can'
			: rule.who === Rule_Who.KEYS
				? 'No key, no agent and no program can'
				: these.length
					? `${both(these)} cannot`
					: 'Those you choose cannot';
	const programs = (rule.programIds ?? []).map((id) => names.programs.get(id) ?? 'a program that is gone');
	const actions = (rule.actions ?? []).map((a) => `“${names.actions?.get(`${rule.programIds?.[0]} ${a}`) ?? a}”`);
	const what =
		{ [Level.READ]: 'do anything', [Level.CHANGE]: 'change or manage anything', [Level.MANAGE]: 'manage anything', [Level.UNSPECIFIED]: actions.length ? `do ${either(actions)}` : 'do what you choose' }[
			rule.level ?? Level.UNSPECIFIED
		] ?? 'do anything';
	const where = rule.allPrograms ? 'in any program' : `in ${either(programs) || 'the programs you choose'}`;
	const around = ways(rule, names.networks);
	return `${who} ${what} ${where}${around.length ? `, unless ${around.join(', or ')}` : ', ever'}.`;
}

const levels = { read: Level.READ, change: Level.CHANGE, manage: Level.MANAGE, actions: Level.UNSPECIFIED } as const;
const whose = { everybody: Rule_Who.EVERYBODY, these: Rule_Who.THESE, keys: Rule_Who.KEYS } as const;
const strengths = { any: Needed.UNSPECIFIED, second_factor: Needed.SECOND_FACTOR, passkey: Needed.PASSKEY } as const;

const wordOf = <T>(all: Record<string, T>, value: T): string | undefined => Object.keys(all).find((word) => all[word] === value);

/** For a call. What the form does not show at the moment is left out. */
export function toRule(id: string, f: RuleForm) {
	const some = f.what === 'actions';
	return {
		id,
		name: f.name.trim(),
		who: whose[f.who],
		these: f.who === 'these' ? [...f.groups.map(group), ...f.people.map(person)].map((h) => toHolder(h)!) : [],
		level: levels[f.what],
		actions: some ? f.actions : [],
		allPrograms: !some && f.where === 'all',
		programIds: some ? [f.program].filter(Boolean) : f.where === 'some' ? f.programs : [],
		networkIds: f.networks,
		// A key does not sign in.
		with: f.who === 'keys' ? Needed.UNSPECIFIED : strengths[f.with],
		lately: f.who !== 'keys' && f.lately
	} satisfies AnyRule;
}

export const emptyRule: RuleForm = {
	name: '',
	who: 'everybody',
	groups: [],
	people: [],
	what: 'manage',
	where: 'all',
	programs: [],
	program: '',
	actions: [],
	networks: [],
	with: 'any',
	lately: false
};

/** For the form. Who and what is gone by now is left out: it matches nothing. */
export function fromRule(rule: Rule, is: { group: (id: string) => boolean; person: (id: string) => boolean; program: (id: string) => boolean; action: (program: string, name: string) => boolean }): RuleForm {
	const these = rule.these.map((h) => read(fromHolder(h)));
	const programs = rule.programIds.filter(is.program);
	const some = rule.level === Level.UNSPECIFIED;
	return {
		name: rule.name,
		who: (wordOf(whose, rule.who as never) ?? 'everybody') as RuleForm['who'],
		groups: these.flatMap((h) => (h.kind === 'group' && is.group(h.id) ? h.id : [])),
		people: these.flatMap((h) => (h.kind === 'person' && is.person(h.id) ? h.id : [])),
		what: (wordOf(levels, rule.level as never) ?? 'manage') as RuleForm['what'],
		where: rule.allPrograms || some ? 'all' : 'some',
		programs: some ? [] : programs,
		program: some ? (programs[0] ?? '') : '',
		actions: rule.actions.filter((a) => is.action(programs[0] ?? '', a)),
		networks: rule.networkIds,
		with: (wordOf(strengths, rule.with as never) ?? 'any') as RuleForm['with'],
		lately: rule.lately
	};
}

/** The programs that a rule is about, of those that take their rights from idp. */
export const covered = (rule: Rule, programs: Obeys[]): Obeys[] => programs.filter((p) => p.connected && (rule.allPrograms || rule.programIds.includes(p.programId)));

/** In how many programs it holds, and where a network that it names does not count. */
export function reach(rule: Rule, programs: Obeys[]): { text: string; blind: Obeys[] } {
	const all = covered(rule, programs);
	const holds = all.filter((p) => p.holds).length;
	const of = all.length === 1 ? '1 program' : `${all.length} programs`;
	return { text: all.length ? `Holds in ${holds} of ${of}` : 'No program follows it yet', blind: rule.networkIds.length ? all.filter((p) => !p.knowsWhere) : [] };
}

/** What a program makes of rules. */
export function obeys(p: Obeys): { good: boolean; text: string } {
	if (p.compares) return { good: false, text: 'It compares only: its own roles still decide.' };
	if (!p.holds) return { good: false, text: 'It has not fetched the last change yet.' };
	return p.knowsWhere ? { good: true, text: 'Rules hold there, and networks count.' } : { good: true, text: 'Rules hold there, but no network counts.' };
}

/** The names that come with the list of rules. */
export const namesIn = ({ networks, programs }: Pick<ListRulesResponse, 'networks' | 'programs'>) => ({
	networks: new Map(networks.map((n) => [n.id, n.name])),
	programs: new Map(programs.map((p) => [p.programId, p.programName]))
});
