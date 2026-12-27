// What people sign in with besides the password (user story 2). What needs an
// older session or a hundred tries is in backend/crates/server/src/account/pg.rs.
import { Code } from '@connectrpc/connect';
import { describe, expect, it } from 'vitest';
import { appCode, Device } from './device.js';
import { Browser, mailsTo, newPerson, refused } from './client.js';
import { AWAY, authorize, redeem, register } from './program.js';
import { addPasskey, site, touch, wantsProof, withPasskey } from './protected.js';

/** In the order of the alphabet: every mail goes out by itself, so one may overtake another. */
const subjects = async (email: string, atLeast: number) => (await mailsTo(email, atLeast)).map((m) => m.Subject).sort();

describe('a passkey', () => {
	it('signs in without a name, and programs learn how', async () => {
		const { device, codes, email } = await withPasskey();
		expect(new Set(codes).size).toBe(10);
		const b = new Browser(site);
		await touch(b, device);
		expect((await b.me.getMe({})).me!.email).toBe(email);
		const { factors } = await b.factor.getFactors({});
		expect(factors!.passkeys).toMatchObject([{ name: 'Phone', usedAt: {} }]);

		const { id, secret } = await register({ everybody: true }, site);
		const { url } = await b.open(authorize(id, { acr_values: 'phr' }, site));
		const { body } = await redeem({ id, secret }, url.searchParams.get('code')!, {}, site);
		const claims = JSON.parse(Buffer.from(String(body.id_token).split('.')[1]!, 'base64url').toString());
		expect(claims).toMatchObject({ acr: 'phr', amr: ['swk', 'user'] });
	});

	it('answers only this site, this question and a person', async () => {
		const { device } = await withPasskey();
		const b = new Browser(site);
		// A fake page elsewhere, another port, and nobody at the device.
		for (const odd of [{ origin: 'https://id.evil.test' }, { origin: 'http://localhost:1' }, { unverified: true }]) {
			await refused(touch(b, device, odd), Code.Unauthenticated);
		}
		const { answer } = await touch(b, device);
		// Somebody who has listened says the same once more.
		const { attempt } = await b.signIn.beginAttempt({});
		await b.signIn.askPasskey({ attempt });
		await refused(b.signIn.tryPasskey({ attempt, answer }), Code.Unauthenticated);
		// A new one is checked in the same way.
		const { question, options } = await b.factor.askNewPasskey({});
		const fake = new Device(site).create(options, { origin: 'https://id.evil.test' });
		await refused(b.factor.addPasskey({ question, answer: fake, name: 'Fake' }), Code.InvalidArgument);
		// The question was good for one answer, and it belongs to who asked.
		const right = { question, answer: new Device(site).create(options), name: 'Late' };
		await refused(b.factor.addPasskey(right), Code.Aborted);
	});

	it('makes the password not enough', async () => {
		const { device, codes, email, password } = await withPasskey();
		const thief = new Browser(site);
		const { attempt, missing } = await thief.enter({ email, password });
		expect(missing).toMatchObject({ app: false, passkey: true });
		await refused(thief.me.getMe({}), Code.Unauthenticated);
		await refused(thief.signIn.tryCode({ attempt, code: '123456' }), Code.Unauthenticated);
		await refused(thief.me.getMe({}), Code.Unauthenticated);

		// The owner without the phone, who has the drawer.
		const code = codes[3]!;
		const b = new Browser(site);
		const begun = await b.enter({ email, password });
		await b.signIn.tryCode({ attempt: begun.attempt, code: ` ${code.toUpperCase().replace(/.{4}/g, '$& ')}` });
		const { factors } = await b.factor.getFactors({});
		expect(factors!.recoveryCodesLeft).toBe(9);
		// It is enough to replace the lost passkey.
		await b.factor.removePasskey({ id: factors!.passkeys[0]!.id });
		await refused(touch(new Browser(site), device), Code.Unauthenticated);
		expect((await b.factor.getFactors({})).factors!.recoveryCodesLeft).toBe(0);
		expect(await addPasskey(b, new Device(site), 'New phone')).toHaveLength(10);
		expect(await subjects(email, 4)).toEqual([
			'A passkey was added',
			'A passkey was added',
			'A passkey was removed',
			'A recovery code was used'
		]);
	});

	it('is not removed when it is the last way in', async () => {
		const { browser, device } = await withPasskey();
		const all = async () => (await browser.factor.getFactors({})).factors!;
		await browser.factor.removePassword({});
		expect((await all()).passwordSetAt).toBeUndefined();
		const [first] = (await all()).passkeys;
		expect(await refused(browser.factor.removePasskey({ id: first!.id }), Code.FailedPrecondition)).toContain('last way');
		// Codes come after a password, and there is none.
		const { secret } = await browser.factor.newApp({});
		await refused(browser.factor.addApp({ secret, code: appCode(secret) }), Code.FailedPrecondition);

		// The same device again is no second way.
		const { question, options } = await browser.factor.askNewPasskey({});
		expect(JSON.parse(options)).toMatchObject({
			excludeCredentials: [{ type: 'public-key' }],
			authenticatorSelection: { residentKey: 'required', userVerification: 'required' }
		});
		const again = { question, answer: device.create(options), name: 'Twice' };
		await refused(browser.factor.addPasskey(again), Code.InvalidArgument);

		await addPasskey(browser, new Device(site), 'Key');
		const [, second] = (await all()).passkeys;
		await browser.factor.renamePasskey({ id: second!.id, name: ' Blue key ' });
		await browser.factor.removePasskey({ id: first!.id });
		expect((await all()).passkeys.map((p) => p.name)).toEqual(['Blue key']);
	});
});

describe('an authenticator app', () => {
	it('is asked after the password, and a code counts once', async () => {
		const { browser, email, password } = await newPerson();
		const other = new Browser();
		await other.enter({ email, password });
		const { secret, address } = await browser.factor.newApp({});
		expect(address).toContain(`secret=${secret}`);
		await refused(browser.factor.addApp({ secret, code: appCode(secret, 5) }), Code.InvalidArgument);
		const first = appCode(secret, -1);
		expect((await browser.factor.addApp({ secret, code: first })).recoveryCodes).toHaveLength(10);
		// Whoever was signed in with the password alone is out.
		await refused(other.me.getMe({}), Code.Unauthenticated);

		const { attempt, missing } = await other.enter({ email, password });
		expect(missing).toMatchObject({ app: true, passkey: false });
		const next = appCode(secret);
		await refused(other.signIn.tryCode({ attempt, code: first }), Code.Unauthenticated);
		await other.signIn.tryCode({ attempt, code: next });
		const again = await new Browser().enter({ email, password });
		// The attempt belongs to its browser.
		await refused(other.signIn.tryCode({ attempt: again.attempt, code: appCode(secret, 1) }), Code.Aborted);
		const { factors } = await other.factor.getFactors({});
		expect(factors).toMatchObject({ appAddedAt: {}, recoveryCodesLeft: 10 });
	});

	it('is asked again for what matters, also by programs', async () => {
		const { browser, email, password } = await newPerson();
		const { id, secret: proof } = await register({ everybody: true });
		const strong = authorize(id, { acr_values: '2' });
		expect((await browser.open(strong)).url.pathname).toBe('/signin');

		const { secret } = await browser.factor.newApp({});
		await browser.factor.addApp({ secret, code: appCode(secret, -1) });
		// The password was typed a moment ago, but it is not the strongest any more.
		await wantsProof(browser.factor.removeApp({}));
		await wantsProof(browser.factor.newRecoveryCodes({}));

		const page = await browser.open(strong);
		expect(page.url.pathname).toBe('/signin');
		const { attempt } = await browser.signIn.beginAttempt({});
		await browser.signIn.tryCode({ attempt, code: appCode(secret) });
		const { url } = await browser.open(page.url.searchParams.get('next')!);
		expect(url.href.startsWith(AWAY)).toBe(true);
		const { body } = await redeem({ id, secret: proof }, url.searchParams.get('code')!);
		const claims = JSON.parse(Buffer.from(String(body.id_token).split('.')[1]!, 'base64url').toString());
		expect(claims).toMatchObject({ acr: '2', amr: ['otp'] });

		const { recoveryCodes } = await browser.factor.newRecoveryCodes({});
		expect(recoveryCodes).toHaveLength(10);
		await browser.factor.removeApp({});
		expect((await new Browser().enter({ email, password })).missing).toBeUndefined();
	});
});
