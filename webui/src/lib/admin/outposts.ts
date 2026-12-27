// What the administration says about an outpost.
import { timestampDate } from '@bufbuild/protobuf/wkt';
import { when } from '../format.js';
import type { Guarding, Outpost } from '../gen/idp/v1/outpost_pb.js';
import { lines, type HostForm } from './schema.js';

/** An outpost asks all the time, and idp writes it down once a minute. */
const QUIET = 3 * 60_000;

/** How it is, for the list and for its own page. */
export function stateOf(o: Outpost, now = new Date()): { tone?: 'good' | 'todo'; text: string } {
	if (!o.joinedAt) {
		return { tone: 'todo', text: o.lineEndsAt ? `Has not joined yet; its line works until ${when(o.lineEndsAt)}` : 'Has not joined, and its line is over' };
	}
	if (!o.askedAt) return { tone: 'good', text: 'Has just joined' };
	const quiet = now.getTime() - timestampDate(o.askedAt).getTime() > QUIET;
	return quiet ? { tone: 'todo', text: `Not heard of since ${when(o.askedAt)}` } : { tone: 'good', text: 'Connected' };
}

export const noHost: HostForm = { name: '', host: '', free: '', user: '', person: '', mail: '', groups: '', sensitive: false };

export const toGuarding = (f: HostForm) => ({
	freePaths: lines(f.free),
	userHeader: f.user,
	nameHeader: f.person,
	emailHeader: f.mail,
	groupsHeader: f.groups,
	sensitive: f.sensitive
});
export const fromGuarding = (g: Guarding) => ({
	free: g.freePaths.join('\n'),
	user: g.userHeader,
	person: g.nameHeader,
	mail: g.emailHeader,
	groups: g.groupsHeader,
	sensitive: g.sensitive
});
/** The names that an app reads beside those of every outpost. */
export const ownHeaders = (g: Guarding): string[] => [g.userHeader, g.nameHeader, g.emailHeader, g.groupsHeader].filter(Boolean);
