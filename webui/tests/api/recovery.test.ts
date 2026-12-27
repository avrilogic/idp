// The way back into an account, by its kind (FR-019, T16): one test per row of
// the table in docu/accounts.md. That a reset waits a day is a test of the
// store (account/pg.rs), which can move the clock.
import { Code } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { Browser, fromMail, idp, mailsTo, newPerson, refused, signedIn } from './client.js';
import { newAdmin, site, withPasskey } from './protected.js';

const LONG = 'horses eat 42 batteries';
const back = new Browser(site);

it('plain: the link is enough, once, and ends every session', async () => {
	const { browser: b, email, password } = await newPerson(site);
	await back.recovery.askLink({ email: ` ${email.toUpperCase()} ` });
	const token = await fromMail(email);
	expect(await back.recovery.lookAtLink({ token })).toMatchObject({ email, needsCode: false });
	// Looking does not use it up; mail scanners do that.
	await back.recovery.lookAtLink({ token });
	await refused(back.recovery.setPasswordByLink({ token, password: 'too short' }), Code.InvalidArgument);
	await back.recovery.setPasswordByLink({ token, password: LONG });
	await refused(back.recovery.setPasswordByLink({ token, password: LONG }), Code.NotFound);
	await refused(b.me.getMe({}), Code.Unauthenticated);
	await refused(signedIn({ email, password }, site), Code.Unauthenticated);
	await signedIn({ email, password: LONG }, site);
	expect((await mailsTo(email, 2)).map((m) => m.Subject)).toContain('Your account has a new password');
});

it('protected: the link needs a recovery code, and never a password (T16)', async () => {
	const { email, password, codes } = await withPasskey();
	await back.recovery.askLink({ email });
	const token = await fromMail(email, 2);
	expect((await back.recovery.lookAtLink({ token })).needsCode).toBe(true);
	for (const code of ['', password, '123456']) {
		await refused(back.recovery.setPasswordByLink({ token, code, password: LONG }), Code.InvalidArgument);
	}
	await back.recovery.setPasswordByLink({ token, code: codes[0]!, password: LONG });
	// The new password still opens nothing alone.
	const { missing } = await new Browser(site).enter({ email, password: LONG });
	expect(missing?.passkey).toBe(true);
	const { attempt } = await back.enter({ email, password: LONG });
	await refused(back.signIn.tryCode({ attempt, code: codes[0]! }), Code.Unauthenticated);
	await back.signIn.tryCode({ attempt, code: codes[1]! });
});

it('only the mailbox is left: an administrator plans a reset, the owner can stop it', async () => {
	const admin = await newAdmin();
	const { browser: b, email } = await withPasskey();
	const { id } = (await b.me.getMe({})).me!;
	const { version } = await admin.browser.people.getPerson({ id });
	await admin.act((how) => admin.browser.people.planReset({ id, version, email }, how));
	expect((await mailsTo(email, 2)).map((m) => m.Subject)).toContain('Your ways to sign in will be removed');
	const { resetAt } = (await b.me.getMe({})).me!;
	expect(Number(resetAt!.seconds) - Date.now() / 1000).toBeGreaterThan(23 * 60 * 60);
	await b.me.stopMyReset({});
	expect((await b.me.getMe({})).me!.resetAt).toBeUndefined();
});

it('administrative: no mail opens it; the command line does', async () => {
	const { browser: b, email, codes } = await newAdmin();
	await back.recovery.askLink({ email });
	const mails = await mailsTo(email, 3);
	const answer = mails.find((m) => m.Subject.startsWith('About your account'));
	expect(answer!.Text).toContain('not opened by mail');
	expect(answer!.Text).not.toContain('#');
	expect(codes).toHaveLength(10);

	const said = await idp('account start-over', { email }, site);
	const password = said.match(/password \(shown once\): (\S+)/)![1]!;
	await refused(b.me.getMe({}), Code.Unauthenticated);
	const again = await signedIn({ email, password }, site);
	// The right rests until there is a second factor.
	await refused(again.people.listPeople({}), Code.FailedPrecondition);
});

it('says the same about an address that nobody has', async () => {
	const nobody = `p-${crypto.randomUUID()}@example.test`;
	expect(await back.recovery.askLink({ email: nobody })).toMatchObject({});
	await refused(back.recovery.lookAtLink({ token: 'x' }), Code.NotFound);
	for (let i = 2; i <= 5; i++) await back.recovery.askLink({ email: nobody });
	await refused(back.recovery.askLink({ email: nobody }), Code.ResourceExhausted);
});
