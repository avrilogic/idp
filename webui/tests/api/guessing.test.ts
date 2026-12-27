import { Code } from '@connectrpc/connect';
import { describe, expect, it } from 'vitest';
import { Browser, guess, idp, mailsTo, newAccount, newPerson, refused, signedIn, somewhere } from './client.js';

describe('guessing', () => {
	const ten = Array.from({ length: 10 }, (_, i) => i);

	it('stops after ten wrong passwords from one address', async () => {
		const who = await newAccount();
		const place = somewhere();
		const from = () => new Browser(undefined, place);
		const wrong = { ...who, password: 'x' };
		await Promise.all(ten.map(() => refused(from().enter(wrong), Code.Unauthenticated)));
		await refused(from().enter(who), Code.ResourceExhausted);
		// What the client says about itself does not help, only the proxy's word.
		await refused(new Browser(undefined, `${somewhere()}, ${place}`).enter(who), Code.ResourceExhausted);
		await signedIn(who);
		// An address without an account is no different.
		const nobody = { email: `p-${crypto.randomUUID()}@example.test`, password: 'x' };
		const there = somewhere();
		await Promise.all(ten.map(() => refused(new Browser(undefined, there).enter(nobody), Code.Unauthenticated)));
		await refused(new Browser(undefined, there).enter(nobody), Code.ResourceExhausted);
	});

	it('takes the first half of an IPv6 address as one', async () => {
		const who = await newAccount();
		const half = `2001:db8:${Math.floor(Math.random() * 65536).toString(16)}:7`;
		const wrong = { ...who, password: 'x' };
		await Promise.all(ten.map((i) => refused(new Browser(undefined, `${half}::${i}`).enter(wrong), Code.Unauthenticated)));
		await refused(new Browser(undefined, `${half}:a:b:c:d`).enter(who), Code.ResourceExhausted);
	});

	it('switches a password off after a hundred, but not for its owner', async () => {
		const { browser, ...who } = await newPerson();
		const wrong = { ...who, password: 'x' };
		await guess(who.email, 100);
		const rests = await refused(new Browser().enter(who), Code.Unauthenticated);
		expect(rests).toBe(await refused(new Browser().enter(wrong), Code.Unauthenticated));
		const mails = await mailsTo(who.email);
		expect(mails).toHaveLength(1);
		expect(mails[0]!.Subject).toBe('Your password was switched off');
		expect(mails[0]!.Text).toContain('100 times in a row');

		await idp('account unlock-password', { email: who.email });
		await signedIn(who);

		await guess(who.email, 101);
		await refused(new Browser().enter(who), Code.Unauthenticated);
		await browser.signIn.signOut({});
		await browser.enter(who);
	});

	it('does not get in the way of eighty people at once', async () => {
		const who = await newAccount();
		// Four passwords are checked at a time, the others wait their turn (T28).
		const all = await Promise.all(Array.from({ length: 80 }, () => signedIn(who)));
		expect(all.every((b) => b.cookies.has('idp_session'))).toBe(true);
	});
});
