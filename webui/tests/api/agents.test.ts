// Keys and agents: what works in place of people (specs/006-machines-and-agents).
import { Code } from '@connectrpc/connect';
import * as oidc from 'openid-client';
import { expect, inject, it } from 'vitest';
import { Level } from '../../src/lib/gen/idp/v1/rights_pb.js';
import { app, fieldNotes, holder, inDays, reading } from './agent.js';
import { Browser, fromMail, mailsTo, newPerson, newTo, refused, signedIn } from './client.js';
import { call, userInfo } from './program.js';
import { newAdmin, site } from './protected.js';

const url = inject('url');

/** What an agent hears when it asks its owner for more. */
async function wish(what: object, bearer: string): Promise<[number, string | undefined]> {
	const headers = { Authorization: `Bearer ${bearer}`, 'Content-Type': 'application/json' };
	const res = await fetch(`${url}/agents/wish`, { method: 'POST', headers, body: JSON.stringify(what) });
	return [res.status, ((await res.json()) as { error?: string }).error];
}

/** Story 1. */
it('a key works at once, where and as long as its owner wants', async () => {
	const [notes, { browser: b, email }, other] = await Promise.all([fieldNotes(), newPerson(), newPerson()]);
	await notes.lets(email);
	const { keys, programs } = await b.agent.listKeys({});
	expect(keys).toEqual([]);
	const its = programs.find((p) => p.id === notes.id)!;
	// Whoever wrote the program said that only a person can manage people.
	expect(its.actions.map((a) => [a.name, a.mine])).toEqual([
		['notebook.read', true],
		['page.edit', false],
		['notebook.delete', false]
	]);
	expect(its.actions[2]!.roles).toEqual(['Administrator']);

	const before = await notes.bundle();
	expect([before.format, before.keys]).toEqual([2, {}]);
	const wanted = { name: 'claude', agent: true, until: inDays(90), limits: [reading(notes.id)] };
	const [heard, { key }] = await Promise.all([notes.hears(before, (n) => Object.keys(n.keys!).length), b.agent.makeKey(wanted)]);
	const sub = (await b.me.getMe({})).me!.id;
	const held = holder(heard, key)!;
	expect(held).toMatchObject({ sub, name: 'claude', agent: true, actions: ['notebook.read'] });
	expect(holder(heard, `${key.slice(0, -1)}${key.endsWith('a') ? 'b' : 'a'}`), 'another secret').toBeUndefined();
	expect(await newTo(b)).toEqual(['A key was made for your account']);
	// It is for programs, never for idp itself.
	expect((await userInfo(key)).status).toBe(401);
	// A program that does not know keys yet sees nothing of them.
	const old = await notes.bundle({ reads: '1' });
	expect([old.format, 'keys' in old]).toEqual([1, false]);

	await notes.bundle({ used: `${held.id} ffff` });
	const [mine] = (await b.agent.listKeys({})).keys;
	expect(mine).toMatchObject({ name: 'claude', version: 1n, app: '', ended: false });
	expect(mine!.limits[0]!.usedAt).toBeTruthy();

	const { id } = mine!;
	const { key: next } = await b.agent.newKeySecret({ id, version: 1n, keep: true });
	expect(await newTo(b)).toContain('A key has a new secret');
	const both = await notes.bundle();
	expect([holder(both, key)?.id, holder(both, next)?.id]).toEqual([held.id, held.id]);
	await refused(b.agent.changeKey({ ...wanted, id, version: 1n }), Code.Aborted);
	await refused(b.agent.makeKey(wanted), Code.AlreadyExists);
	await refused(b.agent.makeKey({ ...wanted, name: 'more', limits: [{ programId: notes.id, actions: ['page.edit'] }] }), Code.InvalidArgument);

	await refused(other.browser.agent.endKey({ id }), Code.NotFound);
	await refused(other.browser.agent.endKeyOf({ id }), Code.PermissionDenied);
	const [gone] = await Promise.all([notes.hears(both, (n) => !Object.keys(n.keys!).length), b.agent.endKey({ id })]);
	expect(holder(gone, next)).toBeUndefined();
});

/** FR-501. */
it('a key of an agent goes on until somebody ends it, if its owner wants that', async () => {
	const [notes, { browser: b, email }] = await Promise.all([fieldNotes(), newPerson()]);
	await notes.lets(email);
	const { key } = await b.agent.makeKey({ name: 'for ever', agent: true, limits: [reading(notes.id)] });
	const heard = await notes.bundle();
	const held = holder(heard, key)!;
	expect([held.agent, 'until' in held]).toEqual([true, false]);
	const [mine] = (await b.agent.listKeys({})).keys;
	expect([mine!.until, mine!.ended]).toEqual([undefined, false]);
	const [gone] = await Promise.all([notes.hears(heard, (n) => !Object.keys(n.keys!).length), b.agent.endKey({ id: mine!.id })]);
	expect(holder(gone, key)).toBeUndefined();
});

/** Story 2: with a library that knows nothing of idp. */
it('an app connects itself, and its person decides', async () => {
	const [notes, other, who, client] = await Promise.all([fieldNotes(), fieldNotes(), newPerson(), app()]);
	const { browser: b, email } = who;
	await notes.lets(email);
	await other.lets(email);
	const none = oidc.None();
	const config = await oidc.discovery(new URL(`${url}/agents`), client, {}, none, { algorithm: 'oauth2', execute: [oidc.allowInsecureRequests] });
	expect(config.serverMetadata()).toMatchObject({ client_id_metadata_document_supported: true, token_endpoint_auth_methods_supported: ['none'] });

	const back = 'http://localhost:4711/back';
	const resource = `${notes.address}/mcp`;
	const [pkceCodeVerifier, expectedState] = [oidc.randomPKCECodeVerifier(), oidc.randomState()];
	const asks = oidc.buildAuthorizationUrl(config, {
		redirect_uri: back,
		scope: 'change offline_access',
		resource,
		state: expectedState,
		code_challenge: await oidc.calculatePKCECodeChallenge(pkceCodeVerifier),
		code_challenge_method: 'S256'
	});
	// Somebody who is not signed in does that first, and comes back to the same question.
	const stranger = new Browser();
	const { url: signIn } = await stranger.open(asks);
	expect(signIn.pathname).toBe('/signin');
	expect(signIn.searchParams.get('next')).toBe(asks.pathname + asks.search);

	const page = await b.open(asks);
	expect(page.url.pathname).toBe('/connect');
	const request = page.url.searchParams.get('request')!;
	await stranger.enter(who);
	await refused(stranger.agent.lookAtApp({ request }), Code.NotFound);
	const look = await b.agent.lookAtApp({ request });
	expect(look).toMatchObject({ app: 'Claude', host: new URL(client).host, onThisComputer: true, trouble: '', level: Level.CHANGE, name: 'Claude' });
	expect(look.program!.id).toBe(notes.id);
	const yes = { request, name: look.name, until: inDays(90), limit: reading(notes.id) };
	await refused(b.agent.connectApp({ ...yes, limit: reading(other.id) }), Code.InvalidArgument);
	await refused(b.agent.connectApp({ ...yes, until: undefined }), Code.InvalidArgument);
	const { address } = await b.agent.connectApp(yes);
	await refused(b.agent.connectApp(yes), Code.NotFound);
	expect((await newTo(b))[0]).toBe('An app was connected with your account');

	const answer = new URL(address);
	expect(answer.origin + answer.pathname).toBe(back);
	const tokens = await oidc.authorizationCodeGrant(config, answer, { pkceCodeVerifier, expectedState }, { resource });
	expect(tokens).toMatchObject({ token_type: 'bearer', scope: 'read', expires_in: 3600 });
	const bundle = await notes.bundle();
	expect(holder(bundle, tokens.access_token)).toMatchObject({ name: 'Claude', agent: true, actions: ['notebook.read'] });
	expect(holder(bundle, tokens.refresh_token!), 'never at a program').toBeUndefined();
	expect((await userInfo(tokens.access_token)).status).toBe(401);

	const next = await oidc.refreshTokenGrant(config, tokens.refresh_token!, { resource });
	expect(next.refresh_token).not.toBe(tokens.refresh_token);
	expect(holder(await notes.bundle(), next.access_token)).toBeTruthy();
	const [key] = (await b.agent.listKeys({})).keys;
	expect(key).toMatchObject({ app: new URL(client).host, agent: true });

	// It stays with its program (T59), and may ask for more there: that is all it can do at idp.
	const { id, version, name } = key!;
	await refused(b.agent.changeKey({ id, version, name, until: inDays(90), limits: [reading(notes.id), reading(other.id)] }), Code.PermissionDenied);
	const edit = { action: 'page.edit', why: 'to fix the typos' };
	expect(await wish({ ...edit, resource }, next.access_token)).toEqual([202, undefined]);
	expect(await wish({ ...edit, resource: other.address }, next.access_token)).toEqual([403, 'refused']);
	expect(await wish({ ...edit, resource: 'https://wiki.example.test' }, next.access_token)).toEqual([404, 'unknown']);
	await refused(b.agent.newKeySecret({ id: key!.id, version: key!.version, keep: false }), Code.FailedPrecondition);
	await oidc.tokenRevocation(config, next.refresh_token!);
	expect(holder(await notes.bundle(), next.access_token)).toBeUndefined();
	expect((await b.agent.listKeys({})).keys).toEqual([]);
});

it('an app that lies or asks for what is not there gets no yes', async () => {
	const [notes, { browser: b, email }] = await Promise.all([fieldNotes(), newPerson()]);
	await notes.lets(email);
	const ask = async (client: string, odd: Record<string, string> = {}) => {
		const params = { client_id: client, redirect_uri: 'http://localhost:1/back', response_type: 'code', state: 's', code_challenge: 'x'.repeat(43), code_challenge_method: 'S256', resource: notes.address, ...odd };
		const { url: at } = await b.open(`/agents/authorize?${new URLSearchParams(params)}`);
		return { at, request: at.searchParams.get('request') ?? '' };
	};
	expect((await ask('')).at.pathname).toBe('/problem');
	for (const [client, odd] of [
		[await app('X', { client_id: 'https://other.example/' }), {}],
		[await app('X', { redirect_uris: ['https://other.example/back'] }), {}],
		[await app('X', { token_endpoint_auth_method: 'client_secret_basic' }), {}],
		[await app(), { redirect_uri: 'https://evil.example/back' }],
		['https://127.0.0.1/client.json', {}],
		['claude', {}]
	] as const) {
		const { request } = await ask(client, odd);
		await refused(b.agent.lookAtApp({ request }), Code.FailedPrecondition);
		await refused(b.agent.refuseApp({ request }), Code.FailedPrecondition);
	}
	const { request } = await ask(await app(), { resource: 'https://wiki.example.test' });
	const look = await b.agent.lookAtApp({ request });
	expect([look.program, !!look.trouble]).toEqual([undefined, true]);
	const { address } = await b.agent.refuseApp({ request });
	expect(address).toBe(`http://localhost:1/back?${new URLSearchParams({ error: 'invalid_target', state: 's', iss: `${url}/agents` })}`);
	const token = await fetch(`${url}/agents/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'refresh_token', client_id: 'x', refresh_token: 'idpr_x' }) });
	expect([token.status, ((await token.json()) as { error: string }).error]).toEqual([400, 'invalid_grant']);
});

/** Story 4. */
it('an agent asks for more, and its owner says yes', async () => {
	const [notes, { browser: b, email }] = await Promise.all([fieldNotes(), newPerson()]);
	await notes.lets(email);
	const limits = [{ programId: notes.id, level: Level.UNSPECIFIED, actions: ['notebook.read'] }];
	const { key } = await b.agent.makeKey({ name: 'claude', agent: true, until: inDays(7), limits });
	const edit = { program: notes.id, action: 'page.edit', why: 'to fix <b>the</b> typos' };
	expect(await wish(edit, 'idpk_x')).toEqual([401, 'invalid_token']);
	expect(await wish({ program: notes.id }, key)).toEqual([400, 'invalid_request']);
	expect(await wish({ ...edit, resource: notes.address }, key), 'one of the two').toEqual([400, 'invalid_request']);
	expect(await wish({ ...edit, action: 'page.print' }, key)).toEqual([404, 'unknown']);
	expect(await wish({ ...edit, action: 'people.manage' }, key)).toEqual([403, 'refused']);
	expect(await wish({ ...edit, action: 'notebook.read' }, key)).toEqual([409, 'has_it']);
	expect(await wish(edit, key)).toEqual([202, undefined]);
	const [mail] = await mailsTo(email);
	expect(mail!.Subject).toBe('An agent asks you for something');
	expect(mail!.Text).not.toContain('typos');
	const [asked] = (await b.agent.listKeys({})).wishes;
	// It waits at the bell until it has an answer, whether it was seen or not.
	const { waiting, entries, count } = await b.notification.listNotifications({});
	expect(waiting).toMatchObject([{ id: asked!.id, title: 'claude asks you for something', target: '/account#keys' }]);
	expect(waiting[0]!.text).not.toContain('typos');
	expect((await b.notification.markRead({ until: entries[0]!.id })).count).toBe(count - 1n);
	expect(asked).toMatchObject({ programId: notes.id, action: 'page.edit', why: 'to fix <b>the</b> typos' });
	await refused(b.agent.grantWish({ id: asked!.id }), Code.InvalidArgument);
	await b.agent.refuseWish({ id: asked!.id });
	expect(await wish(edit, key)).toEqual([403, 'refused']);
	expect((await b.agent.listKeys({})).wishes).toEqual([]);
	expect((await b.notification.lookAtBell({})).count).toBe(0n);
});

/** Story 5. */
it('a program without a kit asks for one decision', async () => {
	const [notes, { browser: b, email }] = await Promise.all([fieldNotes(), newPerson()]);
	await notes.lets(email);
	const { key } = await b.agent.makeKey({ name: 'script', agent: false, limits: [reading(notes.id)] });
	const sub = (await b.me.getMe({})).me!.id;
	const about = await (await fetch(`${url}/.well-known/authzen-configuration`)).json();
	expect(about).toMatchObject({ policy_decision_point: url, access_evaluation_endpoint: `${url}/access/v1/evaluation` });

	const token = async (scope?: string) => (await call('token', { grant_type: 'client_credentials', client_id: notes.id, client_secret: notes.secret, scope })).body.access_token;
	const bearer = await token('access.evaluate');
	const ask = async (path: string, body: object, with_ = bearer) => {
		const headers = { Authorization: `Bearer ${with_}`, 'Content-Type': 'application/json', 'X-Request-ID': 'r-1' };
		const res = await fetch(`${url}/access/v1/${path}`, { method: 'POST', headers, body: JSON.stringify(body) });
		expect(res.headers.get('X-Request-ID')).toBe('r-1');
		return { status: res.status, body: res.status === 200 ? ((await res.json()) as Record<string, unknown>) : undefined };
	};
	const resource = { type: 'program', id: notes.id };
	const one = (subject: object, name: string) => ({ subject, action: { name }, resource });
	const person = { type: 'user', id: sub };
	const machine = { type: 'key', id: key.split('_')[1] };
	expect((await ask('evaluation', one(person, 'notebook.read'))).body).toEqual({ decision: true });
	expect((await ask('evaluation', one(machine, 'notebook.read'))).body).toEqual({ decision: true });
	expect((await ask('evaluation', one(person, 'page.edit'))).body).toEqual({ decision: false, context: { reason: 'missing' } });
	const all = { subject: person, resource, evaluations: [{ action: { name: 'notebook.read' } }, { action: { name: 'page.edit' } }] };
	expect((await ask('evaluations', all)).body!.evaluations).toMatchObject([{ decision: true }, { decision: false }]);
	expect((await ask('evaluation', one(person, 'notebook.read'), await token())).status, 'a token for the events').toBe(403);
	expect((await ask('evaluation', one(person, 'notebook.read'), key)).status, 'a key').toBe(401);
});

/** T58: whoever had the password for an hour may have made one for later. */
it('a new password by mail ends all keys, a changed one does not', async () => {
	const [notes, { browser: b, email }] = await Promise.all([fieldNotes(site), newPerson(site)]);
	await notes.lets(email);
	const { key } = await b.agent.makeKey({ name: 'claude', agent: true, until: inDays(7), limits: [reading(notes.id)] });
	await b.factor.setPassword({ password: 'cows eat 42 batteries' });
	const before = await notes.bundle();
	expect(holder(before, key)?.name).toBe('claude');

	const [back, password] = [new Browser(site), 'horses eat 42 batteries'];
	await back.recovery.askLink({ email });
	const token = await fromMail(email, 2);
	await Promise.all([notes.hears(before, (n) => !Object.keys(n.keys!).length), back.recovery.setPasswordByLink({ token, password })]);
	expect((await (await signedIn({ email, password }, site)).agent.listKeys({})).keys).toEqual([]);
});

it('administrators see and end what works in place of others', async () => {
	const [{ browser: admin }, notes, { browser: b, email }] = await Promise.all([newAdmin(), fieldNotes(site), newPerson(site)]);
	await notes.lets(email);
	await b.agent.makeKey({ name: 'claude', agent: true, until: inDays(7), limits: [reading(notes.id)] });
	const { id: accountId } = (await admin.people.listPeople({ search: email })).people[0]!;
	const { keys } = await admin.agent.listKeysOf({ of: { case: 'accountId', value: accountId } });
	expect(keys.map((k) => k.key!.name)).toEqual(['claude']);
	const there = (await admin.agent.listKeysOf({ of: { case: 'programId', value: notes.id } })).keys;
	expect(there).toMatchObject([{ ownerId: accountId, ownerName: 'Person' }]);
	await admin.agent.endKeyOf({ id: keys[0]!.key!.id });
	expect((await notes.bundle()).keys).toEqual({});
	const [entry] = (await b.log.listOwnEntries({})).entries;
	expect(entry).toMatchObject({ action: 'agent.end', before: expect.stringContaining('"claude"') });
});
