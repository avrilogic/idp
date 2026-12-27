import { Code } from '@connectrpc/connect';
import { describe, expect, inject, it } from 'vitest';
import { Browser, newAccount, newPerson, refused, signedIn } from './client.js';

const names = (b: Browser) => [...b.cookies.keys()].sort();

describe('signing in', () => {
	it('sets cookies scripts cannot read and knows the account', async () => {
		const { email, password } = await newAccount({ name: ' Ada ' });
		const b = new Browser();
		const begun = await b.signIn.beginAttempt({});
		expect(begun.tenantName).toBe('First');
		expect(names(b)).toEqual(['idp_browser']);
		await b.signIn.tryPassword({ attempt: begun.attempt, email: ` ${email.toUpperCase()} `, password });
		expect(names(b)).toEqual(['idp_browser', 'idp_session']);
		expect(b.setCookies).toHaveLength(1);
		for (const part of [/^idp_session=\S+;/, /; HttpOnly/, /; SameSite=Lax/, /; Path=\/;/, /; Max-Age=2592000/]) {
			expect(b.setCookies[0]).toMatch(part);
		}
		// The tests run without HTTPS; else it is Secure and has the prefix.
		expect(b.setCookies[0]).not.toMatch(/Domain/i);
		const { me } = await b.me.getMe({});
		expect(me).toMatchObject({ email, name: 'Ada' });
	});

	it('says the same whatever was wrong', async () => {
		const { email } = await newAccount();
		const b = new Browser();
		const wrong = await refused(b.enter({ email, password: 'x' }), Code.Unauthenticated);
		for (const nobody of ['nobody@example.test', 'no address', '', 'x'.repeat(5000)]) {
			expect(await refused(b.enter({ email: nobody, password: 'x' }), Code.Unauthenticated)).toBe(wrong);
		}
		expect(names(b)).toEqual(['idp_browser']);
	});

	it('belongs to the browser that began it', async () => {
		const who = await newAccount();
		const [victim, thief] = [new Browser(), new Browser()];
		const { attempt } = await thief.signIn.beginAttempt({});
		// Somebody else's link cannot sign the victim in (T13).
		await refused(victim.signIn.tryPassword({ ...who, attempt }), Code.FailedPrecondition);
		await victim.signIn.beginAttempt({});
		await refused(victim.signIn.tryPassword({ ...who, attempt }), Code.Aborted);
		await refused(victim.signIn.tryPassword({ ...who, attempt: crypto.randomUUID() }), Code.Aborted);
		await refused(victim.signIn.tryPassword({ ...who, attempt: 'x' }), Code.NotFound);
		await thief.signIn.tryPassword({ ...who, attempt });
		// And only once.
		await refused(thief.signIn.tryPassword({ ...who, attempt }), Code.Aborted);
	});

	it('gives a new session every time and ends the old one', async () => {
		const who = await newAccount();
		const b = await signedIn(who);
		const old = new Browser();
		old.cookies = new Map(b.cookies);
		await b.enter(who);
		expect(b.cookies.get('idp_session')).not.toBe(old.cookies.get('idp_session'));
		await b.me.getMe({});
		await refused(old.me.getMe({}), Code.Unauthenticated);
	});

	it('ends with signing out', async () => {
		const { browser } = await newPerson();
		const stolen = new Map(browser.cookies);
		await browser.signIn.signOut({});
		expect(browser.setCookies[0]).toMatch(/Max-Age=0/);
		expect(names(browser)).toEqual(['idp_browser']);
		await browser.signIn.signOut({});
		browser.cookies = stolen;
		await refused(browser.me.getMe({}), Code.Unauthenticated);
	});

	it('is needed for everything about oneself', async () => {
		const b = new Browser();
		const calls = [
			() => b.me.getMe({}),
			() => b.factor.getFactors({}),
			() => b.factor.setPassword({}),
			() => b.me.listSessions({}),
			() => b.me.endSession({}),
			() => b.me.endOtherSessions({})
		];
		for (const call of calls) await refused(call(), Code.Unauthenticated);
		b.cookies.set('idp_session', 'made-up');
		await refused(b.me.getMe({}), Code.Unauthenticated);
	});
});

describe('two tenants', () => {
	const other = inject('otherUrl');

	it('share nothing', async () => {
		const email = `p-${crypto.randomUUID()}@example.test`;
		const [first, second] = [await newAccount({ email }), await newAccount({ email }, other)];
		const b = await signedIn(second, other);
		expect((await b.signIn.beginAttempt({})).tenantName).toBe('Second');
		await refused(signedIn(first, other), Code.Unauthenticated);

		// Browsers keep cookies apart by host; somebody who does not.
		const here = new Browser();
		here.cookies = new Map(b.cookies);
		await refused(here.me.getMe({}), Code.Unauthenticated);
		const { attempt } = await b.signIn.beginAttempt({});
		await refused(here.signIn.tryPassword({ ...first, attempt }), Code.Aborted);
	});
});
