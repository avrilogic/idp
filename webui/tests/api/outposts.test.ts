// Outposts: apps without a login, behind a reverse proxy (specs/005-outposts).
import { randomUUID } from 'node:crypto';
import { Code } from '@connectrpc/connect';
import { createRemoteJWKSet, decodeProtectedHeader, importJWK, jwtVerify } from 'jose';
import { describe, expect, it } from 'vitest';
import { idp, newPerson, refused } from './client.js';
import { outpost, until, Visitor, type Kind } from './outpost.js';
import { connect } from './program.js';
import { newAdmin, site } from './protected.js';

/** An administrator, and an outpost that has joined. */
async function home() {
	const admin = await newAdmin();
	const service = admin.browser.outpost;
	const added = await admin.act((how) => service.addOutpost({ name: 'home' }, how));
	const its = async () => (await service.listOutposts({})).outposts.find((o) => o.id === added.id);
	const process = await outpost(added.line);
	await until(async () => !!(await its())?.joinedAt, () => `it has not joined: ${process.log()}`);
	return {
		...admin,
		...process,
		id: added.id,
		line: added.line,
		service,
		its,
		/** Lets it guard a host of its own. */
		guard: async (guarding = {}) => {
			const host = `app-${randomUUID().slice(0, 8)}.example.test`;
			const { programId } = await admin.act((how) => service.addHost({ outpostId: added.id, name: 'Wiki', host, guarding }, how));
			const at = `https://${host}`;
			const there = new Visitor(admin.browser, 'caddy', process.port);
			// 503 while idp has not said what it guards, 403 while this host is not among it.
			await until(async () => (await there.send(at)).status === 302, () => `it does not guard ${host}: ${process.log()}`);
			return { at, host, id: programId };
		}
	};
}

const heard = ({ text }: { text: string }) => JSON.parse(text) as Record<string, string>;

describe('an outpost', () => {
	it.each<Kind>(['nginx', 'caddy', 'traefik'])('signs people in behind %s (US1)', async (kind) => {
		const o = await home();
		const wiki = await o.guard({ freePaths: ['/health', '/api/*'], userHeader: 'Remote-User' });
		const bob = await newPerson(site);
		const b = new Visitor(bob.browser, kind, o.port);

		// Nobody may use it yet, and idp says so.
		expect((await b.open(`${wiki.at}/page?a=b`)).url.pathname).toBe('/denied');
		await idp('client allow', { id: wiki.id, email: bob.email }, site);
		// The first time, from the page that they wanted and back there.
		const page = await b.open(`${wiki.at}/page?a=b&c=%2Fd`);
		expect([page.url.href, page.status], o.log()).toEqual([`${wiki.at}/page?a=b&c=%2Fd`, 200]);
		expect(b.setCookies).toEqual([]);
		expect(heard(page)).toMatchObject({ 'x-idp-user': bob.email, 'remote-user': bob.email, 'x-idp-name': 'Person', 'x-idp-email': bob.email, 'x-idp-groups': '' });

		// What a client sends under these names does not reach the app (T22).
		const forged = { 'sec-fetch-mode': 'navigate', 'x-idp-user': 'ada', 'remote-user': 'ada', 'x-idp-groups': 'admins' };
		expect(heard(await b.send(wiki.at, 'GET', forged))).toMatchObject({ 'x-idp-user': bob.email, 'remote-user': bob.email, 'x-idp-groups': '' });
		const stranger = new Visitor(bob.browser, kind, o.port);
		expect(heard(await stranger.send(`${wiki.at}/health`, 'GET', forged))).toMatchObject({ 'x-idp-user': '', 'remote-user': '', 'x-idp-groups': '' });

		// An app can check the assertion with the keys at its own address.
		const token = heard(page)['x-idp-assertion']!;
		const { keys } = JSON.parse((await b.send(`${wiki.at}/.idp/keys`)).text) as { keys: Record<string, string>[] };
		const key = await importJWK(keys.find((k) => k.kid === decodeProtectedHeader(token).kid)!, 'ES256');
		const { payload } = await jwtVerify(token, key, { issuer: `${wiki.at}/.idp`, audience: wiki.at, typ: 'idp-host+jwt' });
		expect(payload).toMatchObject({ sub: heard(page)['x-idp-id'], email: bob.email });
		// It is none of idp's own tokens.
		await expect(jwtVerify(token, createRemoteJWKSet(new URL(`${site}/oauth/keys`)))).rejects.toThrow();

		// Paths, and what cannot be sent to a sign-in.
		const status = async (path: string, method?: string, headers?: Record<string, string>) => (await stranger.send(wiki.at + path, method, headers)).status;
		expect(await status('/api/a')).toBe(200);
		expect(await status('/api')).toBe(302);
		expect(await status('/', 'POST', { 'sec-fetch-mode': 'navigate' })).toBe(401);
		expect(await status('/', 'GET', { 'sec-fetch-mode': 'cors' })).toBe(401);
		expect((await new Visitor(bob.browser, kind, o.port).send('https://unknown.example.test/')).status).toBe(403);
	});

	it('opens a session only for who has begun it, and leads nowhere else (FR-403, FR-407)', async () => {
		const o = await home();
		const [wiki, bank] = [await o.guard(), await o.guard()];
		const bob = await newPerson(site);
		for (const { id } of [wiki, bank]) await idp('client allow', { id, email: bob.email }, site);
		const b = new Visitor(bob.browser, 'nginx', o.port);

		// The last step, done by another browser.
		const begun = await b.send(`${wiki.at}/.idp/start?to=/`);
		expect(b.setCookies[0]).toMatch(/^__Host-idp_trip=[\w-]{43}; Path=\/; Secure; HttpOnly; SameSite=Lax; Max-Age=900$/);
		const back = await bob.browser.open(begun.headers.location!);
		expect(back.url.origin + back.url.pathname).toBe(`${wiki.at}/.idp/callback`);
		const eve = new Visitor(bob.browser, 'nginx', o.port);
		expect((await eve.send(back.url)).status).toBe(400);
		expect(eve.jars.get(wiki.at)!.size).toBe(0);
		// At another host it is worth nothing either.
		eve.jars.set(bank.at, new Map(b.jars.get(wiki.at)));
		expect((await eve.send(bank.at + back.url.pathname + back.url.search)).status).toBe(400);

		expect((await b.send(back.url)).status).toBe(303);
		expect(b.setCookies).toEqual([expect.stringMatching(/^__Host-idp_outpost=[\w-]{43}; Path=\/; Secure; HttpOnly; SameSite=Lax$/)]);
		expect((await b.send(wiki.at)).status).toBe(200);
		// It counts once.
		expect((await b.send(back.url)).status).toBe(400);

		// The cookie of one host opens no other one.
		const mixed = new Visitor(bob.browser, 'nginx', o.port);
		mixed.jars.set(bank.at, new Map(b.jars.get(wiki.at)));
		expect((await mixed.send(bank.at)).status).toBe(302);

		for (const to of ['https://evil.example.test/', '//evil.example.test', '/\\evil.example.test', '/.idp/logout']) {
			const { headers } = await b.send(`${wiki.at}/.idp/start?to=${encodeURIComponent(to)}`);
			expect(headers.location, to).toBe('/');
		}
		// Nothing in its file opens anything, and nothing of it is idp's.
		const kept = o.kept();
		for (const cookies of b.jars.values()) for (const value of cookies.values()) expect(kept).not.toContain(value);
		expect(kept).not.toMatch(/argon2|idpp_|password/);
	});

	it('goes on after a restart, and closes when it is over (US2)', async () => {
		const o = await home();
		const wiki = await o.guard();
		async function somebody() {
			const p = await newPerson(site);
			await idp('client allow', { id: wiki.id, email: p.email }, site);
			const at = new Visitor(p.browser, 'traefik', o.port);
			expect((await at.open(wiki.at)).status, o.log()).toBe(200);
			return { ...p, at };
		}
		const [out, ended, gone, taken, last] = [await somebody(), await somebody(), await somebody(), await somebody(), await somebody()];
		const status = async ({ at }: { at: Visitor }) => (await at.send(wiki.at)).status;
		const closed = (p: { at: Visitor }, why: string) => until(async () => (await status(p)) === 302, () => `still open, ${why}: ${o.log()}`);

		// It has joined, and needs its line no more.
		await o.stop();
		await o.start();
		for (const p of [out, ended, gone, taken, last]) expect(await status(p), o.log()).toBe(200);

		// They sign out at the app, and idp asks whether there, too.
		const leave = `${wiki.at}/.idp/logout`;
		expect((await out.at.send(leave)).text).toContain('Sign out?');
		expect((await out.at.send(leave, 'POST', { 'sec-fetch-site': 'cross-site' })).status).toBe(403);
		const cookies = new Map(out.at.jars.get(wiki.at));
		const left = await out.at.send(leave, 'POST', { 'sec-fetch-site': 'same-origin' });
		expect((await out.browser.open(left.headers.location!)).url.pathname).toBe('/signout');
		out.at.jars.set(wiki.at, cookies);
		expect(await status(out), 'the cookie of before').toBe(302);

		const { sessions } = await ended.browser.me.listSessions({});
		await ended.browser.me.endSession({ id: sessions.find((s) => s.current)!.id });
		await closed(ended, 'signed out at idp');
		await idp('account suspend', { email: gone.email }, site);
		await closed(gone, 'suspended');
		await idp('client forbid', { id: wiki.id, email: taken.email }, site);
		await closed(taken, 'may not use it any more');
		expect(await status(last)).toBe(200);

		// A host that is taken away, and an outpost that is.
		const bank = await o.guard();
		await o.service.removeHost({ outpostId: o.id, programId: wiki.id });
		await until(async () => (await status(last)) === 403, () => `it still guards the host: ${o.log()}`);
		await o.service.removeOutpost({ id: o.id });
		await until(async () => (await last.at.send(bank.at)).status === 503, () => `it still guards: ${o.log()}`);
		expect(o.kept()).not.toContain('example.test');
	});

	it('joins once, and proves itself for its own hosts only (FR-408)', async () => {
		const o = await home();
		const its = (await o.its())!;
		expect(its).toMatchObject({ name: 'home', hosts: [] });
		expect(its.lineEndsAt).toBeUndefined();
		expect((await connect(o.line, { software_id: 'idp-outpost' })).status).toBe(401);
		// A line for an outpost connects no program.
		const { line } = await o.act((how) => o.service.newLine({ id: o.id }, how));
		expect((await connect(line)).status).toBe(401);

		// Another machine takes its place, and the first one is out.
		const wiki = await o.guard();
		const next = await outpost(line);
		const there = new Visitor(o.browser, 'caddy', next.port);
		await until(async () => (await there.send(wiki.at)).status === 302, () => next.log());
		const before = new Visitor(o.browser, 'caddy', o.port);
		await until(async () => (await before.send(wiki.at)).status === 503, () => o.log());
	});

	it('is for administrators, each change with a touch', async () => {
		const o = await home();
		const host = { outpostId: o.id, name: 'Wiki', host: 'app.example.test' };
		await o.asked((how) => o.service.addOutpost({ name: 'x' }, how));
		await o.asked((how) => o.service.newLine({ id: o.id }, how));
		await o.asked((how) => o.service.addHost(host, how));
		const { outpost: mine } = (await newPerson(site)).browser;
		await refused(mine.listOutposts({}), Code.PermissionDenied);
		await refused(mine.addOutpost({ name: 'x' }), Code.PermissionDenied);
		await refused(mine.removeOutpost({ id: o.id }), Code.PermissionDenied);
	});
});
