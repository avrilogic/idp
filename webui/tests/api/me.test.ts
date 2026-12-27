import { Code } from '@connectrpc/connect';
import { timestampMs } from '@bufbuild/protobuf/wkt';
import { describe, expect, inject, it } from 'vitest';
import { Browser, idp, mailsTo, newPerson, refused, signedIn, withHost } from './client.js';

const url = inject('url');

describe('the own account', () => {
	it('changes its password, which ends the other sessions', async () => {
		const { browser, email, password } = await newPerson();
		const other = await signedIn({ email, password });
		const change = (password: string) => browser.factor.setPassword({ password });
		expect(await refused(change('fourteen chars'), Code.InvalidArgument)).toContain('15');
		expect(await refused(change('password12345678'), Code.InvalidArgument)).toContain('easy to guess');
		expect(await refused(change(email), Code.InvalidArgument)).toContain('easy to guess');
		await other.me.getMe({});

		await change('seven quiet lamps');
		const { factors } = await browser.factor.getFactors({});
		expect(Math.abs(Date.now() - timestampMs(factors!.passwordSetAt!))).toBeLessThan(60_000);
		await refused(other.me.getMe({}), Code.Unauthenticated);
		await refused(signedIn({ email, password }), Code.Unauthenticated);
		await signedIn({ email, password: 'seven quiet lamps' });
		expect((await mailsTo(email))[0]!.Subject).toBe('Your password was changed');
	});

	it('sees its browsers and signs them out', async () => {
		const { browser, ...who } = await newPerson();
		const phone = new Browser();
		phone.headers['User-Agent'] = 'Phone '.repeat(100);
		await phone.enter(who);
		const { sessions } = await browser.me.listSessions({});
		expect(sessions.map((s) => s.current)).toEqual([false, true]);
		expect(sessions[1]).toMatchObject({ browser: 'Test browser', address: browser.headers['X-Forwarded-For'] });
		expect(sessions[0]!.browser).toHaveLength(300);

		// Without a word of the proxy it is the address of the connection.
		delete phone.headers['X-Forwarded-For'];
		await phone.enter(who);
		const addresses = (await browser.me.listSessions({})).sessions.map((s) => s.address);
		expect(addresses).toEqual(['127.0.0.1', browser.headers['X-Forwarded-For']]);

		// Not those of somebody else.
		const stranger = (await newPerson()).browser;
		const [{ id } = { id: '' }] = (await browser.me.listSessions({})).sessions;
		await refused(stranger.me.endSession({ id }), Code.NotFound);
		await phone.me.getMe({});
		await browser.me.endSession({ id });
		await refused(phone.me.getMe({}), Code.Unauthenticated);
		await refused(browser.me.endSession({ id }), Code.NotFound);

		await phone.enter(who);
		await browser.me.endOtherSessions({});
		await refused(phone.me.getMe({}), Code.Unauthenticated);
		expect((await browser.me.listSessions({})).sessions).toHaveLength(1);
	});

	it('is out at once when it is suspended', async () => {
		const { browser, ...who } = await newPerson();
		await idp('account suspend', { email: who.email });
		await refused(browser.me.getMe({}), Code.Unauthenticated);
		// Only who knows the password learns why.
		await refused(signedIn({ ...who, password: 'x' }), Code.Unauthenticated);
		expect(await refused(signedIn(who), Code.FailedPrecondition)).toContain('suspended');
		await idp('account resume', { email: who.email });
		await signedIn(who);
	});
});

it('the log fits its seals', async () => {
	expect(await idp('audit check', {})).toContain('as they were written');
});

describe('http', () => {
	it('answers the probes whatever the host', async () => {
		for (const path of ['/healthz', '/readyz']) {
			expect(await withHost('10.0.0.7', path)).toEqual({ status: 200, text: 'ok' });
		}
	});

	it('knows only its hosts', async () => {
		const begin = '/idp.v1.SignInService/BeginAttempt';
		expect((await withHost(new URL(url).host, begin, 'POST')).status).toBe(200);
		for (const host of ['evil.test', '127.0.0.1', 'localhost']) {
			expect((await withHost(host, begin, 'POST')).status, host).toBe(404);
		}
	});

	it('refuses a page of another site', async () => {
		const { browser } = await newPerson();
		const session = browser.cookies.get('idp_session');
		browser.headers = { 'Sec-Fetch-Site': 'cross-site', Origin: 'https://evil.test' };
		await expect(browser.me.getMe({})).rejects.toThrow();
		const res = await fetch(url + '/idp.v1.MeService/GetMe', {
			method: 'POST',
			headers: { 'Content-Type': 'application/json', Cookie: `idp_session=${session}`, Origin: 'https://evil.test' },
			body: '{}'
		});
		expect(res.status).toBe(403);
		browser.headers = { 'Sec-Fetch-Site': 'same-origin', Origin: url };
		await browser.me.getMe({});
	});

	it('sets the protective headers', async () => {
		const { headers } = await fetch(url + '/healthz');
		expect(headers.get('x-content-type-options')).toBe('nosniff');
		expect(headers.get('x-frame-options')).toBe('DENY');
		expect(headers.get('referrer-policy')).toBe('same-origin');
		expect(headers.get('content-security-policy')).toBe("default-src 'none'; frame-ancestors 'none'");
	});

	it('refuses a request that is too large', async () => {
		const { browser } = await newPerson();
		await refused(browser.me.endSession({ id: 'x'.repeat(2 << 20) }), Code.ResourceExhausted);
	});
});
