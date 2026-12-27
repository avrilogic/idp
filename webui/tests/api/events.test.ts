// What programs hear of (specs/002-confirmed-sign-in/contracts/http.md).
import { createLocalJWKSet, decodeJwt, jwtVerify, type JSONWebKeySet } from 'jose';
import { expect, inject, it } from 'vitest';
import { idp, newPerson } from './client.js';
import { call, codeFor, redeem, register, userInfo } from './program.js';

const url = inject('url');

interface Answer {
	sets: Record<string, string>;
	moreAvailable: boolean;
}
interface Picture {
	stream: string;
	epoch: number;
	number: number;
	sessions: { sid: string; sub: string; live: boolean; txn?: string }[];
	accounts: { sub: string; state: string; claims?: Record<string, unknown> }[];
}

/** A program that listens, with a token of its own. */
async function listener() {
	const who = await register({ everybody: true });
	const token = async (scope?: string) => {
		const form = { grant_type: 'client_credentials', client_id: who.id, client_secret: who.secret, scope };
		return call('token', form);
	};
	const { body, headers } = await token();
	expect(headers.get('idp-epoch')).toMatch(/^\d+$/);
	expect(body).toMatchObject({ token_type: 'Bearer', expires_in: 600, scope: 'ssf.read ssf.manage' });
	const ask = async (path: string, what: object = {}, method = 'POST', bearer = body.access_token) => {
		const res = await fetch(`${url}/events/${path}`, {
			method,
			headers: { Authorization: `Bearer ${bearer}`, 'Content-Type': 'application/json' },
			body: method === 'POST' ? JSON.stringify(what) : undefined
		});
		const text = await res.text();
		return { status: res.status, headers: res.headers, body: text ? JSON.parse(text) : undefined };
	};
	const keys = createLocalJWKSet((await (await fetch(`${url}/events/keys`)).json()) as JSONWebKeySet);
	/** What it hears, checked as the kit does; it takes what it has read. */
	const hears = async (ack: string[] = [], more: object = {}) => {
		const res = await ask('poll', { ack, ...more });
		expect(res.status).toBe(200);
		const { sets } = res.body as Answer;
		const events = [];
		for (const [jti, set] of Object.entries(sets)) {
			const { payload, protectedHeader } = await jwtVerify(set, keys, { issuer: url, audience: who.id });
			expect(protectedHeader.typ).toBe('secevent+jwt');
			expect(payload.jti).toBe(jti);
			const [kind, content] = Object.entries(payload.events as object)[0]!;
			events.push({ jti, number: payload.idp_number as number, kind: kind.split('/').at(-1), content, payload });
		}
		return { events, at: res.headers.get('idp-events'), ids: events.map((e) => e.jti) };
	};
	const compare = async (sessions: string[] = [], accounts: string[] = []) => {
		const res = await ask('compare', { sessions, accounts });
		expect(res.status).toBe(200);
		return res.body as Picture;
	};
	return { ...who, token, ask, hears, compare };
}

it('a program hears of a sign-in before it has the code, and of the end until it has taken it', async () => {
	const [wiki, { browser, email }] = await Promise.all([listener(), newPerson()]);
	const { stream, epoch, number } = await wiki.compare();
	const account = (await browser.me.getMe({})).me!.id;

	const code = await codeFor(browser, wiki.id, { nonce: 'n-1', scope: 'openid email' });
	const begun = await wiki.hears();
	expect(begun.at).toBe(`${epoch}.${number + 1}`);
	expect(begun.events).toMatchObject([
		{ jti: `${stream}.${number + 1}`, number: number + 1, kind: 'session-established', content: { amr: ['pwd'] } }
	]);
	expect(begun.events[0]!.payload.txn).toBe('n-1');
	const subject = begun.events[0]!.payload.sub_id as { user: { sub: string }; session: { id: string } };
	expect(subject.user.sub).toBe(account);

	const signedIn = await redeem(wiki, code);
	const { sid } = decodeJwt(signedIn.body.id_token as string) as { sid: string };
	expect(subject.session.id, 'the session of the ID token').toBe(sid);
	const known = await wiki.hears(begun.ids);
	expect(known.events).toMatchObject([{ kind: 'token-claims-change', content: { claims: { email } } }]);
	expect(known.events[0]!.payload.sub_id).toEqual({ format: 'iss_sub', iss: url, sub: account });

	// Nothing new: it waits, and hears of the end at once.
	const waits = wiki.hears(known.ids);
	const [visit] = (await browser.visit.listVisits({})).visits;
	await browser.visit.endVisit({ sessionId: visit!.sessionId, programId: wiki.id });
	const over = await waits;
	expect(over.events).toMatchObject([{ kind: 'session-revoked', payload: { sub_id: { session: { id: sid } } } }]);
	expect((await userInfo(signedIn.body.access_token)).status).toBe(401);

	// FR-107: the page says that the program has not confirmed, until it has.
	const unheard = async () => (await browser.visit.listVisits({})).unheard.map((u) => [u.programName, u.silentSince]);
	expect(await unheard()).toEqual([['Program', undefined]]);
	expect((await wiki.hears([], { returnImmediately: true })).ids).toEqual(over.ids);
	expect((await wiki.hears(over.ids, { returnImmediately: true })).ids).toEqual([]);
	expect(await unheard()).toEqual([]);
});

it('a comparison says what is open, whatever was lost', async () => {
	const [wiki, ada, eve] = await Promise.all([listener(), newPerson(), newPerson()]);
	const signIn = async (p: typeof ada) => {
		const { body } = await redeem(wiki, await codeFor(p.browser, wiki.id));
		return decodeJwt(body.id_token as string) as { sid: string; sub: string };
	};
	const [hers, evil] = [await signIn(ada), await signIn(eve)];
	await idp('account suspend', { email: eve.email });
	const { sessions, accounts, number } = await wiki.compare([hers.sid, evil.sid, 'no id'], [hers.sub, evil.sub, 'no id']);
	expect(sessions).toMatchObject([{ sid: hers.sid, sub: hers.sub, live: true }]);
	expect(accounts.sort((a, b) => a.state.localeCompare(b.state))).toMatchObject([
		{ sub: evil.sub, state: 'closed' },
		{ sub: hers.sub, state: 'open' },
		{ sub: 'no id', state: 'unknown' }
	]);
	await idp('account resume', { email: eve.email });
	const { events } = await wiki.hears();
	expect(events).toMatchObject([{ number: number + 1, kind: 'account-enabled' }]);
});

it('a stream as others open, look at, check and close it', async () => {
	const wiki = await listener();
	const about = (await (await fetch(`${url}/.well-known/ssf-configuration`)).json()) as Record<string, string>;
	expect(about).toMatchObject({ issuer: url, configuration_endpoint: `${url}/events/stream`, jwks_uri: `${url}/events/keys` });
	expect(await wiki.ask('poll', { returnImmediately: true })).toMatchObject({ status: 404, body: { error: 'no_stream' } });
	expect(await wiki.ask('stream', {}, 'GET')).toMatchObject({ status: 200, body: [] });
	const { status, body } = await wiki.ask('stream');
	expect({ status, body }).toMatchObject({ status: 201, body: { aud: wiki.id, delivery: { endpoint_url: `${url}/events/poll` } } });
	expect((await wiki.ask('stream')).status).toBe(409);
	const which = `?stream_id=${body.stream_id}`;
	expect((await wiki.ask(`stream${which}`, {}, 'GET')).body).toEqual(body);
	expect((await wiki.ask(`status${which}`, {}, 'GET')).body).toEqual({ stream_id: body.stream_id, status: 'enabled' });

	const check = { stream_id: body.stream_id, state: 'hello' };
	expect((await wiki.ask('verify', check)).status).toBe(204);
	const again = await wiki.ask('verify', check);
	expect([again.status, again.headers.get('retry-after')]).toEqual([429, '60']);
	const { events, ids } = await wiki.hears();
	expect(events).toMatchObject([{ kind: 'verification', content: { state: 'hello' } }]);
	const wrong = { setErrs: { [ids[0]!]: { err: 'jws', description: 'I cannot read it' } }, returnImmediately: true };
	expect((await wiki.hears([], wrong)).ids).toEqual([]);
	expect((await wiki.ask(`stream${which}`, {}, 'DELETE')).status).toBe(204);
	expect((await wiki.ask('poll')).status).toBe(404);
});

it('nobody hears what is not meant for them', async () => {
	const [wiki, { browser }] = await Promise.all([listener(), newPerson()]);
	const { body } = await redeem(wiki, await codeFor(browser, wiki.id));
	const none = await wiki.ask('poll', {}, 'POST', '');
	expect(none.status).toBe(401);
	const theirs = await wiki.ask('poll', {}, 'POST', body.access_token);
	expect([theirs.status, theirs.headers.get('www-authenticate')]).toEqual([401, 'Bearer error="invalid_token"']);
	const narrow = (await wiki.token('ssf.read')).body;
	expect(narrow.scope).toBe('ssf.read');
	expect((await wiki.ask('compare', {}, 'POST', narrow.access_token)).status).toBe(403);
	expect((await wiki.token('openid')).body.error).toBe('invalid_scope');
	expect((await userInfo(narrow.access_token)).status, 'a program is nobody').toBe(401);
	const open = await register({ public: true });
	const { status } = await call('token', { grant_type: 'client_credentials', client_id: open.id });
	expect(status, 'whoever cannot prove who they are gets none').toBe(401);

	// Four may wait at once; the fifth is told so.
	await wiki.compare();
	const waiting = Array.from({ length: 5 }, () => wiki.ask('poll'));
	expect((await Promise.race(waiting)).status).toBe(429);
	await redeem(wiki, await codeFor(browser, wiki.id));
	const all = (await Promise.all(waiting)).map((r) => r.status).sort();
	expect(all).toEqual([200, 200, 200, 200, 429]);
});
