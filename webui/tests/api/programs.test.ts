import { describe, expect, inject, it } from 'vitest';
import { Browser, idp, newAccount, newPerson, signedIn } from './client.js';
import { authorize, AWAY, codeFor, learned, problem, program, redeem, refusal, register, through, userInfo } from './program.js';

describe('signing in to programs', () => {
	it('says who it is (US1.1), and asks no second time (US1.2)', async () => {
		const who = await newAccount({ name: 'Ada' });
		const b = new Browser();
		const [first, second] = await Promise.all([program({ everybody: true }), program({ everybody: true, rs256: true })]);
		const start = Math.floor(Date.now() / 1000);

		const { claims, access } = learned(await through(b, await first.login(b), who));
		const { me } = await b.me.getMe({});
		const person = { sub: me!.id, email: who.email, email_verified: true, name: 'Ada' };
		expect(claims).toMatchObject({ ...person, iss: inject('url'), aud: first.id, acr: '1', amr: ['pwd'] });
		expect(claims.auth_time).toBeGreaterThanOrEqual(start);
		expect(Number(claims.exp) - Number(claims.iat)).toBe(120);
		expect((await userInfo(access)).body).toEqual(person);

		const other = learned(await second.login(b)).claims;
		expect(other).toMatchObject({ ...person, aud: second.id });
		expect(other.sid).not.toBe(claims.sid);
		// Only what the scopes name.
		const bare = learned(await first.login(b, '?scope=openid')).claims;
		expect(Object.keys(bare).sort()).toEqual(
			['acr', 'amr', 'aud', 'auth_time', 'exp', 'iat', 'iss', 'nonce', 'sid', 'sub'].sort()
		);
	});

	it('signs in again when the program wants it (US1.3)', async () => {
		const { browser: b, ...who } = await newPerson();
		const p = await program({ everybody: true });
		const before = learned(await p.login(b));
		for (const how of ['?prompt=login', '?max_age=0']) {
			const { claims } = learned(await through(b, await p.login(b, how), who));
			expect(claims.sub).toBe(before.claims.sub);
		}
		// Whoever is signed in at programs stays so.
		expect((await userInfo(before.access)).status).toBe(200);
		expect((await b.me.listSessions({})).sessions).toHaveLength(1);
		expect(learned(await p.login(b, '?max_age=3600')).claims.sub).toBe(before.claims.sub);

		const nobody = await p.login(new Browser(), '?prompt=none');
		expect(nobody.status).toBe(403);
		expect(nobody.text).toContain('login_required');
		learned(await p.login(b, '?prompt=none'));
	});

	it('leads to the page for new people when the program wants it (009, FR-930)', async () => {
		const { browser: b, ...who } = await newPerson();
		const p = await program({ everybody: true });
		const stranger = new Browser();
		const page = await p.login(stranger, '?prompt=create');
		expect(page.url.pathname).toBe('/join');
		// Whoever has an account after all signs in there, and the request waits.
		await stranger.enter(who);
		const { claims } = learned(await stranger.open(page.url.searchParams.get('next')!));
		// Whoever is signed in goes straight back, and proves nothing again.
		const straight = learned(await p.login(b, '?prompt=create')).claims;
		expect(straight.sub).toBe(claims.sub);
		// Somebody signed in who has to prove it again has an account.
		expect((await p.login(b, '?prompt=create&max_age=0')).url.pathname).toBe('/signin');
		expect((await p.login(new Browser(), '?prompt=create%20login')).text).toContain('invalid_request');
		expect(p.config.serverMetadata().prompt_values_supported).toContain('create');
	});

	it('lets in only who may use the program (US1.4)', async () => {
		const [{ id, secret }, ada] = await Promise.all([register(), newPerson()]);
		const b = ada.browser;
		const page = await b.open(authorize(id, { state: 'x&y' }));
		expect(page.url.pathname).toBe('/denied');
		const next = page.url.searchParams.get('next')!;
		// Reloading shows the same page; the person says when to go back.
		expect((await b.open(next)).url.pathname).toBe('/denied');
		const back = await b.open(`${next}&refuse=yes`);
		expect(refusal(back)).toBe('access_denied');
		expect(back.url.searchParams.get('state')).toBe('x&y');
		expect(refusal(await b.open(authorize(id, { prompt: 'none' })))).toBe('access_denied');

		await idp('client allow', { id, email: ada.email });
		const { body } = await redeem({ id, secret }, await codeFor(b, id));
		expect((await userInfo(body.access_token)).status).toBe(200);
		const waiting = await codeFor(b, id);
		await idp('client forbid', { id, email: ada.email });
		expect((await userInfo(body.access_token)).status).toBe(401);
		expect((await redeem({ id, secret }, waiting)).body.error).toBe('invalid_grant');
		expect((await b.open(authorize(id))).url.pathname).toBe('/denied');
	});

	it('answers nobody it does not know (US1.5)', async () => {
		const [{ id }, { browser: b }] = await Promise.all([register({ everybody: true }), newPerson()]);
		for (const redirect_uri of [`${AWAY}/`, AWAY.slice(0, -1), AWAY.toUpperCase(), `${AWAY}?x`, 'https://evil.test/', undefined]) {
			expect(problem(await b.open(authorize(id, { redirect_uri })))).toBe('/problem?reason=redirect-address');
		}
		expect(problem(await b.open(authorize('nobody')))).toBe('/problem?reason=unknown-program');
		expect(problem(await b.open(`${authorize(id)}&client_id=${id}`))).toBe('/problem?reason=unreadable');
		expect(problem(await b.open(`${authorize(id)}&state=a&state=b`))).toBe('/problem?reason=unreadable');
		// The programs of one tenant do not exist in another (T24).
		const other = await signedIn(await newAccount({}, inject('otherUrl')), inject('otherUrl'));
		expect(problem(await other.open(authorize(id, {}, inject('otherUrl'))))).toBe('/problem?reason=unknown-program');
	});

	it('tells the program what is wrong with its request', async () => {
		const [{ id }, { id: old }, { id: open }, { browser: b }] = await Promise.all([
			register({ everybody: true }),
			register({ everybody: true, 'no-pkce': true }),
			register({ everybody: true, public: true }),
			newPerson()
		]);
		const none = { code_challenge: undefined, code_challenge_method: undefined };
		for (const [who, changes, error] of [
			[id, { response_type: 'token' }, 'unsupported_response_type'],
			[id, { scope: 'email' }, 'invalid_scope'],
			[id, { request: 'x' }, 'request_not_supported'],
			[id, none, 'invalid_request'],
			[id, { code_challenge_method: 'plain' }, 'invalid_request'],
			[open, none, 'invalid_request']
		] as const) {
			expect(refusal(await b.open(authorize(who, changes))), JSON.stringify(changes)).toBe(error);
		}
		await codeFor(b, old, none);
		await expect(register({ public: true, 'no-pkce': true })).rejects.toThrow('only a program with a secret');
	});

	it('finds the session when another site sends a form', async () => {
		const [{ id }, { browser: b }] = await Promise.all([register({ everybody: true }), newPerson()]);
		const form = Object.fromEntries(new URL(authorize(id)).searchParams);
		const { url } = await b.post('/oauth/authorize', form);
		expect(url.searchParams.get('code')).toBeTruthy();
		expect(problem(await b.post('/oauth/authorize', {}))).toBe('/problem?reason=unknown-program');
	});
});
