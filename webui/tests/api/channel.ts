// A program that keeps a channel to idp and answers its questions
// (specs/017-settings-of-programs/contracts/channel.md).
import { create, type MessageInitShape } from '@bufbuild/protobuf';
import { createClient } from '@connectrpc/connect';
import { createConnectTransport } from '@connectrpc/connect-node';
import { inject, onTestFinished } from 'vitest';
import { AnswerSchema, ChannelService, OpenRequestSchema, RefusalCode, Subject, type Question } from '../../src/lib/gen/idp/v1/channel_pb.js';
import { MailWay, WaysPreset } from '../../src/lib/gen/idp/v1/ways_pb.js';
import { call } from './program.js';

type What = MessageInitShape<typeof AnswerSchema>['what'];
type Say = MessageInitShape<typeof OpenRequestSchema>['what'];

/** What it says next, one thing after the other. */
class Mouth implements AsyncIterable<MessageInitShape<typeof OpenRequestSchema>> {
	private readonly said: Say[] = [];
	private wake = () => {};
	private over = false;
	say(what: Say) {
		this.said.push(what);
		this.wake();
	}
	close() {
		this.over = true;
		this.wake();
	}
	async *[Symbol.asyncIterator]() {
		for (;;) {
			while (this.said.length) yield create(OpenRequestSchema, { what: this.said.shift()! });
			if (this.over) return;
			await new Promise<void>((done) => (this.wake = done));
		}
	}
}

/** The token that opens one. */
export async function channelToken(who: { id: string; secret?: string }, url = inject('url')) {
	const { body } = await call('token', { grant_type: 'client_credentials', scope: 'channel', client_id: who.id, client_secret: who.secret }, url);
	return body.access_token as string;
}

/** Opens a channel, and answers each question with what `answer` says. */
export async function channel(
	who: { id: string; secret?: string },
	answer: (q: Question) => What | Promise<What>,
	more: { token?: string; subjects?: Subject[]; first?: Say; url?: string } = {}
) {
	const { url = inject('url'), subjects = [Subject.NOTIFICATIONS] } = more;
	const token = more.token ?? (await channelToken(who, url));
	const mouth = new Mouth();
	const end = new AbortController();
	const transport = createConnectTransport({ baseUrl: url, httpVersion: '2' });
	mouth.say(more.first ?? { case: 'hello', value: { subjects } });
	const heard = createClient(ChannelService, transport).open(mouth, { headers: { Authorization: `Bearer ${token}` }, signal: end.signal });
	const all = heard[Symbol.asyncIterator]();
	const first = await all.next();
	const over = (async () => {
		for (;;) {
			const { value, done } = await all.next();
			if (done) return;
			if (value.what.case !== 'question') continue;
			const q = value.what.value;
			void Promise.resolve(answer(q)).then((what) => mouth.say({ case: 'answer', value: { number: q.number, what } }));
		}
	})();
	over.catch(() => {});
	const leave = () => {
		mouth.close();
		end.abort();
	};
	onTestFinished(leave);
	return { welcome: first.value?.what.case, over, leave };
}

/** A program with a few kinds of news. Its rule: what guards the account stays. With `devices`, it shows news on so many. */
export function settings(devices?: number) {
	const kinds = [
		{ kind: 'comments', name: 'Comments', text: 'Somebody writes under your note', heading: 'Your notes', listed: true, mail: MailWay.DAILY },
		{ kind: 'shares', name: 'Shared with you', text: 'Somebody lets you read or write', heading: 'Your notes', listed: true, mail: MailWay.AT_ONCE },
		{ kind: 'storage', name: 'Storage', text: 'Your notebook is nearly full', heading: 'Your notebook', listed: true, mail: MailWay.AT_ONCE }
	].map((k) => ({ ...k, mails: [MailWay.AT_ONCE, MailWay.DAILY, MailWay.NEVER], push: k.mail === MailWay.AT_ONCE }));
	const now = { preset: WaysPreset.QUIET, kinds };
	const asked: Question[] = [];
	const ways = (): What => ({
		case: 'ways',
		value: {
			preset: now.preset,
			ways: now.kinds,
			always: ['Somebody signs in to your notebook from a new place', 'Your notebook is moved or deleted'],
			page: '/settings/notifications',
			withPush: devices !== undefined,
			devices
		}
	});
	const answer = (q: Question): What => {
		asked.push(q);
		if (q.ask.case === 'preset') now.preset = q.ask.value.preset;
		if (q.ask.case === 'way') {
			const { kind, listed, mail } = q.ask.value;
			const one = now.kinds.find((k) => k.kind === kind);
			if (!one) return { case: 'refusal', value: { code: RefusalCode.NOT_ALLOWED, text: 'this guards your notebook, so it always comes' } };
			Object.assign(one, { listed, mail });
			now.preset = WaysPreset.OWN;
		}
		if (q.ask.case === 'push') {
			const { kind, push } = q.ask.value;
			const one = now.kinds.find((k) => k.kind === kind);
			if (!one) return { case: 'refusal', value: { code: RefusalCode.NOT_ALLOWED, text: 'this guards your notebook, so it always comes' } };
			one.push = push;
			now.preset = WaysPreset.OWN;
		}
		return ways();
	};
	return { now, asked, answer };
}
