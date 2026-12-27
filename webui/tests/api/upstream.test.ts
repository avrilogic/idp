// Signing in with another service, e.g. Google (US6). When an address needs no
// code by mail (FR-035) is a table in backend/crates/core/src/upstream/mod.rs:
// that depends on who the issuer is.
import { Code } from '@connectrpc/connect';
import { beforeAll, describe, expect, inject, it } from 'vitest';
import { Browser, fromMail, idp, mailsTo, newPerson, refused } from './client.js';
import { CLIENT, comeBack, type Odd } from './issuer.js';
import { newAdmin, site, withPasskey } from './protected.js';

let admin: Awaited<ReturnType<typeof newAdmin>>;
let upstream = '';
beforeAll(async () => {
	admin = await newAdmin();
	await admin.act((how) => admin.browser.upstream.setUpstream({ issuer: inject('issuer'), ...CLIENT }, how));
	upstream = (await new Browser(site).signIn.beginAttempt({})).upstreams.find((u) => u.name === 'Test')!.id;
});

/** A browser that has been here, but not for this. */
async function anotherBrowser() {
	const b = new Browser(site);
	await b.signIn.beginAttempt({});
	return b;
}

/** Somebody with an account at the service. */
const somebody = (email = `p-${crypto.randomUUID()}@elsewhere.test`) => ({ sub: crypto.randomUUID(), email, email_verified: true, name: 'Ada' });

/** Goes there and comes back. */
async function arrive(b: Browser, who: object, odd?: Odd) {
	const { attempt } = await b.signIn.beginAttempt({});
	const { address } = await b.signIn.askUpstream({ attempt, upstream });
	const { code, state } = comeBack(address, { ...who }, odd);
	expect(state).toBe(attempt);
	return { attempt, code, answer: await b.signIn.tryUpstream({ attempt, code }) };
}

async function link(b: Browser, who: object) {
	const { address } = await b.factor.askNewLink({ upstream });
	const { code, state } = comeBack(address, { ...who });
	await b.factor.addLink({ question: state, code });
	return { code, question: state };
}

describe('a linked account', () => {
	it('opens the one it was linked to from inside, until the link is removed (US6.1)', async () => {
		const { browser: b, email } = await newPerson(site);
		const who = somebody();
		const { code, question } = await link(b, who);
		await refused(b.factor.addLink({ question, code }), Code.Aborted);
		const { factors } = await b.factor.getFactors({});
		expect(factors!.links).toMatchObject([{ name: 'Test', shown: who.email, upstream }]);
		expect((await mailsTo(email))[0]!.Text).toContain(`Test (${who.email})`);

		// Its address there may change; who it is does not.
		const elsewhere = new Browser(site);
		const { answer } = await arrive(elsewhere, { ...who, email: 'changed@elsewhere.test' });
		expect([answer.missing, answer.stranger]).toEqual([undefined, undefined]);
		expect((await elsewhere.me.getMe({})).me!.email).toBe(email);

		// One account elsewhere opens one here.
		await refused(link((await newPerson(site)).browser, who), Code.AlreadyExists);

		await b.factor.removeLink({ id: factors!.links[0]!.id });
		expect((await arrive(new Browser(site), who)).answer.stranger).toBeTruthy();
		await refused(elsewhere.me.getMe({}), Code.Unauthenticated);
		const actions = (await b.log.listOwnEntries({})).entries.map((e) => e.action);
		expect(actions).toEqual(expect.arrayContaining(['upstream.link', 'upstream.unlink']));
	});

	it('is not found by its address (US6.2)', async () => {
		const { email } = await newPerson(site);
		const b = new Browser(site);
		const [same, other] = [await arrive(b, somebody(email)), await arrive(b, somebody())];
		// Nothing tells whether somebody here has the address.
		const { stranger } = same.answer;
		expect(stranger).toMatchObject({ ...other.answer.stranger, email });
		await refused(b.me.getMe({}), Code.Unauthenticated);
	});

	it('stands for the password: a protected account asks for more (US6.3)', async () => {
		const { browser: b, codes, email } = await withPasskey();
		const who = somebody();
		await link(b, who);
		const elsewhere = new Browser(site);
		const { attempt, answer } = await arrive(elsewhere, who);
		expect(answer.missing).toMatchObject({ app: false, passkey: true });
		await refused(elsewhere.me.getMe({}), Code.Unauthenticated);
		await elsewhere.signIn.tryCode({ attempt, code: codes[0]! });
		expect((await elsewhere.me.getMe({})).me!.email).toBe(email);
	});

	it('does not open the administration (US6.4)', async () => {
		const { browser: b, email } = await newPerson(site);
		const who = somebody();
		await link(b, who);
		await idp('account give-admin', { email }, site);
		const elsewhere = new Browser(site);
		await arrive(elsewhere, who);
		await refused(elsewhere.people.listPeople({}), Code.FailedPrecondition);
	});

	it('opens a new account for whoever was invited, also at another address', async () => {
		const guest = `p-${crypto.randomUUID()}@example.test`;
		await admin.browser.people.invite({ email: guest });
		const b = new Browser(site);
		const { attempt } = await arrive(b, somebody());
		// What the service says about the address is not enough: it is not Google.
		await refused(b.join.join({ attempt, name: 'Ada' }), Code.Aborted);
		const { codeId } = await b.join.askJoinCode({ token: await fromMail(guest) });
		const call = { attempt, codeId, code: await fromMail(guest, 2), name: 'Ada' };
		await refused((await anotherBrowser()).join.join(call), Code.Aborted);
		expect((await b.join.join(call)).email).toBe(guest);
		expect((await b.me.getMe({})).me!.email).toBe(guest);
		const factors = (await b.factor.getFactors({})).factors!;
		expect(factors.passwordSetAt).toBeUndefined();
		// The only way in stays.
		await refused(b.factor.removeLink({ id: factors.links[0]!.id }), Code.FailedPrecondition);
	});
});

describe('an answer', () => {
	const now = Math.floor(Date.now() / 1000);
	it.each<[string, Odd]>([
		['for somebody else', { claims: { aud: 'another-client' } }],
		['that is over', { claims: { exp: now - 120 } }],
		['to another question', { claims: { nonce: 'another' } }],
		['in the name of another service', { claims: { iss: 'https://accounts.google.com' } }],
		['with a forged signature', { forged: true }]
	])('%s is refused (FR-034)', async (_, odd) => {
		const b = new Browser(site);
		await refused(arrive(b, somebody(), odd), Code.InvalidArgument);
		await refused(b.me.getMe({}), Code.Unauthenticated);
	});

	it('counts once, and only in the browser that asked', async () => {
		const b = new Browser(site);
		const { attempt } = await b.signIn.beginAttempt({});
		const { address } = await b.signIn.askUpstream({ attempt, upstream });
		const { code } = comeBack(address, somebody());
		await refused((await anotherBrowser()).signIn.tryUpstream({ attempt, code }), Code.Aborted);
		await b.signIn.tryUpstream({ attempt, code });
		await refused(b.signIn.tryUpstream({ attempt, code }), Code.Aborted);
		// The code of one question is no answer to another one.
		const second = await b.signIn.beginAttempt({});
		await b.signIn.askUpstream({ attempt: second.attempt, upstream });
		await refused(b.signIn.tryUpstream({ attempt: second.attempt, code }), Code.InvalidArgument);
	});
});

it('only administrators set it up, for this one change, and see no secret', async () => {
	const { browser: b, asked } = admin;
	const call = { issuer: inject('issuer'), clientId: 'other' };
	await asked((how) => b.upstream.setUpstream(call, how));
	await refused((await newPerson(site)).browser.upstream.listUpstreams({}), Code.PermissionDenied);
	const { upstreams, redirect } = await b.upstream.listUpstreams({});
	expect(redirect).toBe(`${site}/upstream/callback`);
	expect(upstreams).toMatchObject([{ name: 'Test', id: upstream, clientId: CLIENT.clientId }]);
	expect(JSON.stringify(upstreams, (_, v) => (typeof v === 'bigint' ? String(v) : v))).not.toContain(CLIENT.clientSecret);
	// Services that nobody allowed where idp runs do not get in (T26).
	await refused(
		admin.act((how) => b.upstream.setUpstream({ issuer: 'http://127.0.0.1:1', ...CLIENT }, how)),
		Code.NotFound
	);
	// The other tenant has nothing of it.
	expect((await new Browser().signIn.beginAttempt({})).upstreams).toEqual([]);
});
