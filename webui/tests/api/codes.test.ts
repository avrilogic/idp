import { describe, expect, it } from 'vitest';
import { idp, newPerson } from './client.js';
import { AWAY, codeFor, redeem, register, userInfo } from './program.js';

describe('redeeming a code', () => {
	it('works once; a second time ends what came of the first (T8)', async () => {
		const [p, { browser: b }] = await Promise.all([register({ everybody: true }), newPerson()]);
		const code = await codeFor(b, p.id);
		const { status, headers, body } = await redeem(p, code);
		expect(status).toBe(200);
		expect(headers.get('Cache-Control')).toBe('no-store');
		expect((await userInfo(body.access_token)).status).toBe(200);
		expect((await redeem(p, code)).body.error).toBe('invalid_grant');
		expect((await userInfo(body.access_token)).status).toBe(401);
		// The person is still signed in at idp.
		await b.me.getMe({});
	});

	it('is for its program, its address and its verifier alone', async () => {
		const [p, other, open, { browser: b }] = await Promise.all([
			register({ everybody: true }),
			register({ everybody: true }),
			register({ everybody: true, public: true }),
			newPerson()
		]);
		const code = await codeFor(b, p.id);
		for (const [who, changes, error] of [
			[p, { redirect_uri: `${AWAY}/` }, 'invalid_grant'],
			[p, { redirect_uri: undefined }, 'invalid_grant'],
			[p, { code_verifier: 'x'.repeat(43) }, 'invalid_grant'],
			[p, { code_verifier: undefined }, 'invalid_grant'],
			[p, { code: 'x' }, 'invalid_grant'],
			[p, { code: undefined }, 'invalid_request'],
			[p, { grant_type: 'password' }, 'unsupported_grant_type'],
			[p, { client_secret: 'x' }, 'invalid_client'],
			[p, { client_secret: undefined }, 'invalid_client'],
			[p, { client_secret: other.secret }, 'invalid_client'],
			[p, { client_id: 'nobody' }, 'invalid_client'],
			[p, { client_id: undefined }, 'invalid_client'],
			[other, {}, 'invalid_grant'],
			[open, {}, 'invalid_grant'],
			[open, { client_secret: 'x' }, 'invalid_client']
		] as const) {
			const { status, body } = await redeem(who, code, changes);
			expect(body.error, JSON.stringify(changes)).toBe(error);
			expect(status).toBe(error === 'invalid_client' ? 401 : 400);
		}
		// None of that has used it up.
		expect((await redeem(p, code)).status).toBe(200);
		expect((await redeem(open, await codeFor(b, open.id))).status).toBe(200);
	});

	it('takes the old and the new secret, until the next one', async () => {
		const [{ id, secret }, { browser: b }] = await Promise.all([register({ everybody: true }), newPerson()]);
		const next = async () => (await idp('client new-secret', { id })).match(/shown once\): (\S+)/)![1]!;
		const works = async (secret?: string) => (await redeem({ id, secret }, await codeFor(b, id))).status === 200;
		const second = await next();
		expect([await works(secret), await works(second)]).toEqual([true, true]);
		const third = await next();
		expect([await works(secret), await works(second), await works(third)]).toEqual([false, true, true]);
	});

	it('is over when the session is (FR-061)', async () => {
		const [p, one, two] = await Promise.all([register({ everybody: true }), newPerson(), newPerson()]);
		for (const [who, end] of [
			[one, () => one.browser.signIn.signOut({})],
			[two, () => idp('account suspend', { email: two.email })]
		] as const) {
			const { body } = await redeem(p, await codeFor(who.browser, p.id));
			const waiting = await codeFor(who.browser, p.id);
			await end();
			expect((await userInfo(body.access_token)).status).toBe(401);
			expect((await redeem(p, waiting)).body.error).toBe('invalid_grant');
		}
	});
});
