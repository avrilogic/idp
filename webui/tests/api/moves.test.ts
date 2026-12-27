// Accounts that programs had themselves, and passwords typed in programs
// (specs/003-accounts-from-services/contracts/http.md).
import { scryptSync } from 'node:crypto';
import { Code } from '@connectrpc/connect';
import { decodeJwt } from 'jose';
import { beforeAll, expect, it } from 'vitest';
import { Browser, fromMail, mailsTo, newPerson, refused, signedIn, somewhere } from './client.js';
import { AWAY, authorize, call, challenge, redeem, register } from './program.js';
import { newAdmin, site, wantsProof, withPasskey } from './protected.js';

let admin: Awaited<ReturnType<typeof newAdmin>>;
beforeAll(async () => void (admin = await newAdmin()));

/** A program with these settings, and what it may send. */
async function program(may: { mayType?: boolean; mayMove?: boolean }) {
	const who = await register({ everybody: true }, site);
	const { program: p } = await admin.browser.program.getProgram({ id: who.id });
	const settings = { ...p!.settings!, ...may };
	await admin.act((how) => admin.browser.program.changeProgram({ id: who.id, version: p!.version, settings }, how));
	const proof = { client_id: who.id, client_secret: who.secret };
	const asks = { redirect_uri: AWAY, scope: 'openid email', code_challenge: challenge, code_challenge_method: 'S256' };
	return {
		...who,
		/** Address and password as typed there. */
		type: (typed: { email: string; password: string }, from = somewhere(), more: Record<string, string | undefined> = {}) =>
			call('challenge', { ...proof, ...asks, username: typed.email, password: typed.password, client_ip: from, user_agent: 'Typed', ...more }, site),
		change: (form: Record<string, string>) => call('password', { ...proof, client_ip: somewhere(), ...form }, site),
		push: async (more: Record<string, string>) => {
			const res = await call('par', { ...proof, ...asks, response_type: 'code', state: 's', ...more }, site);
			return { ...res, request: String(res.body.request_uri), at: `/oauth/authorize?${new URLSearchParams({ client_id: who.id, request_uri: String(res.body.request_uri) })}` };
		}
	};
}

const claimsOf = (res: { body: Record<string, unknown> }) => decodeJwt(res.body.id_token as string);
/** Where a page of ours leads back to the program. */
const next = (at: { url: URL }) => at.url.searchParams.get('next')!;

it('somebody types their password in a program that may ask for it', async () => {
	const [wiki, { browser, ...ada }] = await Promise.all([program({ mayType: true }), newPerson(site)]);
	const found = (await (await fetch(`${site}/.well-known/openid-configuration`)).json()) as Record<string, string>;
	expect(found.authorization_challenge_endpoint).toBe(`${site}/oauth/challenge`);

	const typed = await wiki.type(ada, '203.0.113.9');
	expect(typed.status, JSON.stringify(typed.body)).toBe(200);
	const tokens = await redeem(wiki, typed.body.authorization_code as string, {}, site);
	const claims = claimsOf(tokens);
	expect(claims).toMatchObject({ email: ada.email, amr: ['pwd'] });
	const { sessions } = await browser.me.listSessions({});
	const there = sessions.find((s) => s.typedIn)!;
	expect(there).toMatchObject({ typedIn: wiki.id, browser: 'Typed', address: '203.0.113.9' });

	// A new password, there: the other sessions end, that one goes on.
	const sid = claims.sid as string;
	const another = 'a much better password';
	const change = (current: string, fresh: string) => wiki.change({ sid, current_password: current, new_password: fresh });
	expect((await change('wrong', another)).body).toEqual({ error: 'access_denied' });
	expect((await change(ada.password, 'short')).body).toMatchObject({ error: 'weak_password' });
	expect(await change(ada.password, another)).toMatchObject({ status: 200, body: {} });
	await refused(browser.me.getMe({}), Code.Unauthenticated);
	// T18: of a password typed somewhere new the owner hears, as of a new browser.
	const told = (await mailsTo(ada.email, 2)).map((m) => m.Text).join('\n');
	expect(told).toContain('set it there');
	expect(told).toContain('typed in Program, from a network');
	expect((await wiki.type({ ...ada, password: another })).status).toBe(200);
});

it('whoever typed it in the program signs out there without a question', async () => {
	const [wiki, { browser, ...ada }] = await Promise.all([program({ mayType: true }), newPerson(site)]);
	const typed = await wiki.type(ada);
	const token = (await redeem(wiki, typed.body.authorization_code as string, {}, site)).body.id_token as string;
	const there = async () => (await browser.me.listSessions({})).sessions.filter((s) => s.typedIn).length;
	expect(await there()).toBe(1);
	// Signed in here as well, and that stays.
	const out = await browser.open(`/oauth/logout?${new URLSearchParams({ client_id: wiki.id, id_token_hint: token })}`);
	expect(`${out.url.pathname}${out.url.search}`).toBe('/signout?done=yes');
	expect(await there()).toBe(0);
});

it('T18: a program gets nobody in who has more to lose, and no other program takes passwords', async () => {
	// One after the other: one passkey cannot confirm two things at the same time.
	const plain = await program({});
	const [wiki, { browser, ...ada }, eve] = await Promise.all([program({ mayType: true }), newPerson(site), withPasskey()]);
	expect((await plain.type(ada)).body).toMatchObject({ error: 'unauthorized_client' });
	const missing = await wiki.type(ada, undefined, { client_ip: undefined });
	expect(missing.body).toMatchObject({ error: 'invalid_request' });
	const wrong = [
		{ ...ada, password: 'x' },
		{ email: 'nobody@example.test', password: ada.password }
	];
	for (const who of wrong) expect(await wiki.type(who)).toMatchObject({ status: 400, body: { error: 'access_denied' } });

	await browser.factor.setOnlyHere({ onlyHere: true });
	expect((await browser.factor.getFactors({})).factors!.onlyHere).toBe(true);
	for (const who of [eve, admin, ada]) {
		const sent = await wiki.type(who);
		expect(sent, who.email).toMatchObject({ status: 400, body: { error: 'redirect_to_web' } });
		// The page there knows the address and leads back.
		const b = new Browser(site);
		const request = sent.body.request_uri as string;
		const page = await b.open(`/oauth/authorize?${new URLSearchParams({ client_id: wiki.id, request_uri: request })}`);
		expect(page.url.pathname).toBe('/signin');
		expect(await b.visit.lookAtRequest({ request })).toMatchObject({ email: who.email, programId: wiki.id });
		const { sessions } = who === ada ? await browser.me.listSessions({}) : { sessions: [] };
		expect(sessions.filter((s) => s.typedIn)).toEqual([]);
	}
	const b = new Browser(site);
	const sent = await wiki.type(ada);
	const page = await b.open(`/oauth/authorize?${new URLSearchParams({ client_id: wiki.id, request_uri: sent.body.request_uri as string })}`);
	await b.enter(ada);
	expect((await b.open(next(page))).url.searchParams.get('code')).toBeTruthy();
});

it('an account of a program belongs to one here once its owner says yes', async () => {
	const [wiki, { browser, ...ada }] = await Promise.all([program({ mayMove: true }), newPerson(site)]);
	const moving = { idp_purpose: 'move', move_email: 'ada@elsewhere.test', move_name: 'Ada there' };
	// T25: only the program may say so, and only one that is allowed to.
	const said = await browser.open(authorize(wiki.id, moving, site));
	expect(said.url.searchParams.get('error')).toBe('invalid_request');
	expect((await (await program({})).push(moving)).body).toMatchObject({ error: 'unauthorized_client' });

	const { at, request } = await wiki.push(moving);
	const page = await browser.open(at);
	expect(page.url.pathname).toBe('/move');
	const look = await browser.move.lookAtMove({ request });
	expect(look).toMatchObject({ programName: 'Program', separate: false, email: 'ada@elsewhere.test', myEmail: ada.email, needsSignIn: false, hasPassword: false });
	// Nobody else's browser learns of it.
	await refused(new Browser(site).move.lookAtMove({ request }), Code.NotFound);
	await refused((await newPerson(site)).browser.move.agree({ request }), Code.NotFound);
	expect((await browser.open(next(page))).url.pathname, 'without a yes it comes back').toBe('/move');

	await browser.move.agree({ request });
	const code = (await browser.open(next(page))).url.searchParams.get('code')!;
	const claims = claimsOf(await redeem(wiki, code, {}, site));
	expect(claims).toMatchObject({ email: ada.email, idp_purpose: 'move' });
	const mails = await mailsTo(ada.email);
	expect(mails[0]!.Subject).toBe('An account now belongs to yours');
	const its = async () => (await admin.browser.program.getProgram({ id: wiki.id })).connected;
	expect(await its()).toBe(1n);
	const plain = await wiki.push({});
	const usual = (await browser.open(plain.at)).url.searchParams.get('code')!;
	expect(claimsOf(await redeem(wiki, usual, {}, site)).idp_purpose, 'an ordinary sign-in says nothing').toBeUndefined();

	// And back: only right after signing in.
	const away = await wiki.push({ idp_purpose: 'separate' });
	const door = await browser.open(away.at);
	expect(door.url.pathname).toBe('/signin');
	await wantsProof(browser.move.agree({ request: away.request }));
	await browser.enter(ada);
	expect((await browser.open(next(door))).url.pathname).toBe('/move');
	expect(await browser.move.lookAtMove({ request: away.request })).toMatchObject({ separate: true, myEmail: ada.email });
	await browser.move.agree({ request: away.request });
	const left = (await browser.open(next(door))).url.searchParams.get('code')!;
	expect(claimsOf(await redeem(wiki, left, {}, site))).toMatchObject({ sub: claims.sub, idp_purpose: 'separate' });
	expect((await mailsTo(ada.email, 2))[0]!.Subject).toBe('An account leaves yours');

	const again = await wiki.push(moving);
	const no = await browser.open(`${again.at}&refuse=yes`);
	expect(no.url.searchParams.get('error')).toBe('access_denied');
});

it('T25: who has no account opens one with a code to the address and the password from the program', async () => {
	const wiki = await program({ mayMove: true });
	const email = `m-${crypto.randomUUID()}@example.test`;
	const [salt, old] = [Buffer.from('0123456789abcdef'), 'old one'];
	const b64 = (b: Buffer) => b.toString('base64').replace(/=+$/, '');
	const hash = `$scrypt$ln=14,r=8,p=1$${b64(salt)}$${b64(scryptSync(old, salt, 32, { N: 16384, r: 8, p: 1 }))}`;
	const wrongForm = await wiki.push({ idp_purpose: 'move', move_hash: 'md5:abc' });
	expect(wrongForm.body).toMatchObject({ error: 'invalid_request' });

	const { at, request } = await wiki.push({ idp_purpose: 'move', move_email: email, move_name: 'Ada', move_hash: hash });
	const b = new Browser(site);
	const page = await b.open(at);
	expect(page.url.pathname).toBe('/move');
	expect(await b.move.lookAtMove({ request })).toMatchObject({ email, name: 'Ada', hasPassword: true, myEmail: '' });
	const { codeId } = await b.move.askMoveCode({ request });
	const code = (await fromMail(email)).replace(' ', '');
	const enter = (password: string, same = true, right = code) => b.move.moveIn({ request, codeId, code: right, name: 'Ada', password, same });
	await refused(enter('another'), Code.Unauthenticated);
	await refused(enter('short', false), Code.InvalidArgument);
	expect(await enter(old)).toMatchObject({ email });
	await b.enter({ email, password: old });
	const done = await b.open(next(page));
	expect(claimsOf(await redeem(wiki, done.url.searchParams.get('code')!, {}, site))).toMatchObject({ email, idp_purpose: 'move' });
	expect(await signedIn({ email, password: old }, site)).toBeTruthy();
});
