import type { Timestamp } from '@bufbuild/protobuf/wkt';
import { ClearingUp, type OpenDeletions } from '../gen/idp/v1/deletion_pb.js';
import { HealthState, type GetHealthResponse } from '../gen/idp/v1/health_pb.js';
import type { Asking } from '../gen/idp/v1/pairing_pb.js';
import type { Person } from '../gen/idp/v1/people_pb.js';
import type { Program } from '../gen/idp/v1/program_pb.js';
import type { ProgramRights } from '../gen/idp/v1/rights_pb.js';
import type { Part } from '../account/protection.js';
import { count } from './access.js';
import { endingSoon, untilText } from './effect.js';
import { describe } from './health.js';

/** Something an administrator should look at. */
export interface Todo {
	title: string;
	text: string;
	href: string;
	/** idp does not do its work; the others are only advice. */
	urgent: boolean;
}

export interface State {
	/** Everything that is watched does its work. */
	good: boolean;
	title: string;
	text: string;
	todos: Todo[];
	/** One for each thing that is watched. */
	watched: Part['state'][];
}

/** This many days before a role ends, it stands on the first page. */
export const SOON = 3;

const small = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'];
const seen = { [HealthState.GOOD]: 'on', [HealthState.LATE]: 'low', [HealthState.OFF]: 'off', [HealthState.UNSPECIFIED]: 'off' } as const;

/** A program that says itself when it has cleared up has so many days before it stands on the first page. */
const CLEARS_UP = 1;
const DAY = 86400;
const daysSince = (t: Timestamp | undefined) => (Date.now() / 1000 - Number(t?.seconds ?? 0)) / DAY;

/** What programs say about roles, and what people, groups and programs are called, by id. */
interface Roles {
	rights: ProgramRights[];
	names: Map<string, string>;
}

/** Whether all is well, and what is worth a look. `more`: there are more people than these. */
export function stateOf({ items }: GetHealthResponse, people: Person[], more: boolean, programs: Program[], roles: Roles = { rights: [], names: new Map() }, askings: Asking[] = [], deletions: OpenDeletions[] = []): State {
	const todos: Todo[] = [];
	for (const item of items) {
		// The journal comes with the backup and says nothing of its own then.
		if (item.state === HealthState.GOOD || (item.state === HealthState.OFF && item.name === 'journal')) continue;
		const { title, text, advice = '' } = describe(item);
		todos.push({ title: `${title}: ${text[0]!.toLowerCase()}${text.slice(1)}`, text: advice, href: '/admin/health', urgent: true });
	}
	const urgent = todos.length;

	for (const { name, host } of askings) {
		todos.push({ title: `“${name}” asks to be connected`, text: `It is at ${host}. Its own page shows the code for it.`, href: '/admin/connect', urgent: false });
	}

	if (!more && people.filter((p) => p.admin && !p.suspended && !p.leaving).length === 1) {
		todos.push({
			title: 'Only one administrator',
			text: 'If they lose what they sign in with, only the command line helps.',
			href: '/admin/people',
			urgent: false
		});
	}
	for (const { id, settings, access } of programs) {
		// A program that has a role in it is nobody who could open it.
		const given = roles.rights.some((r) => r.programId === id && r.grants.some((g) => g.holder?.who.case !== 'programId'));
		if (access && !given && !access.everybody && !access.groupIds.length && !access.peopleIds.length) {
			todos.push({ title: `Nobody may use ${settings?.name}`, text: 'Let a group or single people in.', href: `/admin/programs/${id}`, urgent: false });
		}
	}

	const called = new Map(programs.map((p) => [p.id, p.settings?.name ?? p.id]));
	for (const d of deletions) {
		const itself = d.clearingUp === ClearingUp.SAID;
		if (itself && daysSince(d.accounts[0]?.goneAt) < CLEARS_UP) continue;
		todos.push({
			title: `${called.get(d.programId) ?? d.programId} may still have ${count(Number(d.count), 'deleted account', 'deleted accounts')}`,
			text: itself ? 'It has heard of it, and has not cleared up yet.' : 'It does not say whether it has cleared up. Look there, and tick it off here.',
			href: `/admin/programs/${d.programId}#deleted`,
			urgent: false
		});
	}
	for (const r of roles.rights) {
		const [name, page] = [called.get(r.programId) ?? r.title, `/admin/programs/${r.programId}`];
		if (r.waiting) {
			const text = r.version ? `Version ${r.waiting.version} gives somebody more. Until you say yes, version ${r.version} counts.` : 'Until you say yes, no role counts there.';
			todos.push({ title: `${name} asks for more`, text, href: `${page}/manifest`, urgent: false });
		}
		if (r.failed) todos.push({ title: `${name} sent a list with mistakes`, text: 'Its roles stay as they were.', href: `${page}#roles`, urgent: false });
		const title = (role: string) => r.roles.find((one) => one.id === role)?.title ?? 'a role';
		for (const g of endingSoon(r.grants, SOON)) {
			const who = g.holder?.who.case === 'everybody' ? 'everybody' : (roles.names.get(String(g.holder?.who.value)) ?? 'somebody');
			todos.push({ title: `“${title(g.role)}” in ${name} ends for ${who}`, text: `It lasts ${untilText(g.until)}.`, href: `${page}#roles`, urgent: false });
		}
		for (const own of r.roles.filter((one) => one.own && !r.grants.some((g) => g.role === one.id))) {
			todos.push({ title: `Nobody has the role “${own.title}”`, text: `It was made here for ${name}. Give it, or remove it.`, href: `${page}#contents`, urgent: false });
		}
	}

	return {
		good: !urgent,
		title: !urgent ? 'Everything works' : urgent === 1 ? 'One thing needs you' : `${small[urgent] ?? urgent} things need you`,
		text: urgent ? 'It stands below, with what to do about it.' : 'Backup, mail and keys do what they should.',
		todos,
		watched: items.map((i) => seen[i.state])
	};
}
