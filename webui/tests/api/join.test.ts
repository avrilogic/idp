// Invitations, addresses, and what the log says about it (US3.1, US7).
import { Code } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { Browser, fromMail, mailsTo, newPerson, refused, signedIn } from './client.js';
import { newAdmin, site, touch, withPasskey } from './protected.js';

const LONG = 'horses eat 42 batteries';
const someone = () => `p-${crypto.randomUUID()}@example.test`;

it('an invitation becomes an account in the groups it names (US3.1)', async () => {
	const { browser: b } = await newAdmin();
	const email = someone();
	const { id: family } = await b.people.addGroup({ name: `family ${crypto.randomUUID()}` });
	await b.people.invite({ email, groupIds: [family] });
	const first = await fromMail(email);
	// Sent once more, the first link counts no more.
	await b.people.invite({ email, groupIds: [family] });
	const token = await fromMail(email, 2);
	const guest = new Browser(site);
	await refused(guest.join.lookAtInvitation({ token: first }), Code.NotFound);
	expect((await guest.join.lookAtInvitation({ token })).email).toBe(email);

	const { codeId } = await guest.join.askJoinCode({ token });
	const code = await fromMail(email, 3);
	const open = (part: object) => guest.join.join({ codeId, code, name: 'Bob', password: LONG, ...part });
	await refused(open({ password: 'too short' }), Code.InvalidArgument);
	await refused(open({ password: `${email} 1` }), Code.InvalidArgument);
	await refused(open({ code: '00000000' === code ? '1' : '00000000' }), Code.InvalidArgument);
	await open({});
	await refused(open({}), Code.Aborted);
	await refused(guest.join.lookAtInvitation({ token }), Code.NotFound);

	const bob = await signedIn({ email, password: LONG }, site);
	expect((await bob.me.getMe({})).me).toMatchObject({ email, name: 'Bob', admin: false });
	const { people } = await b.people.listPeople({ search: email });
	expect(people[0]!.groupIds).toEqual([family]);
	expect((await b.people.listInvitations({})).invitations.map((i) => i.email)).not.toContain(email);
	await refused(b.people.invite({ email }), Code.AlreadyExists);
});

it('five wrong codes are enough', async () => {
	const { browser: b } = await newAdmin();
	const email = someone();
	await b.people.invite({ email });
	const guest = new Browser(site);
	const { codeId } = await guest.join.askJoinCode({ token: await fromMail(email) });
	const code = await fromMail(email, 2);
	const open = (code: string) => guest.join.join({ codeId, code, name: 'Bob', password: LONG });
	for (let i = 0; i < 5; i++) await refused(open(code === '11111111' ? '2' : '11111111'), Code.InvalidArgument);
	await refused(open(code), Code.Aborted);
});

it('says early whether a code is right, and gives no more tries for it (FR-1002)', async () => {
	const { browser: b } = await newAdmin();
	const guest = new Browser(site);
	const invited = async () => {
		const email = someone();
		await b.people.invite({ email });
		const { codeId } = await guest.join.askJoinCode({ token: await fromMail(email) });
		return { codeId, code: await fromMail(email, 2) };
	};
	const wrong = (code: string) => (code === '11111111' ? '2' : '11111111');
	const { codeId, code } = await invited();
	const check = (code: string) => guest.join.checkJoinCode({ codeId, code });
	for (let i = 0; i < 4; i++) {
		await refused(check(wrong(code)), Code.InvalidArgument);
		await check(code);
	}
	await guest.join.join({ codeId, code, name: 'Bob', password: LONG });
	await refused(check(code), Code.Aborted);

	const second = await invited();
	const again = (code: string) => guest.join.checkJoinCode({ codeId: second.codeId, code });
	for (let i = 0; i < 5; i++) await refused(again(wrong(second.code)), Code.InvalidArgument);
	await refused(again(second.code), Code.Aborted);
	await refused(guest.join.join({ ...second, name: 'Bob', password: LONG }), Code.Aborted);
});

it('strangers get an account only where everybody does, and learn nothing about others', async () => {
	const { browser: b } = await newAdmin();
	const { settings } = await b.settings.getSettings({});
	const stranger = new Browser(site);
	const email = someone();
	try {
		await refused(stranger.join.askJoinCode({ email }), Code.PermissionDenied);
		await b.settings.changeSettings({ settings: { ...settings!, openSignUp: true } });
		expect((await stranger.signIn.beginAttempt({})).openSignUp).toBe(true);
		const { codeId } = await stranger.join.askJoinCode({ email });
		await stranger.join.join({ codeId, code: await fromMail(email), name: 'Eve', password: LONG });
		// Asking looks the same for an address that has an account; only whoever
		// reads the mail is told.
		const again = await stranger.join.askJoinCode({ email });
		const code = await fromMail(email, 2);
		const said = await refused(stranger.join.join({ codeId: again.codeId, code, name: 'Eve', password: LONG }), Code.AlreadyExists);
		expect(said).toContain('already an account');
	} finally {
		await b.settings.changeSettings({ settings });
	}
	// The log has the setting with both values, and no address of anybody.
	const { entries } = await b.log.listEntries({ action: 'tenant.' });
	const [closed, opened] = entries.filter((e) => e.action === 'tenant.set_sign_up');
	expect([closed!.before, closed!.after, opened!.before, opened!.after]).toEqual(['open', 'by invitation', 'by invitation', 'open']);
});

it('a new address counts after its own code, and an old one opens the way back (FR-020)', async () => {
	const { browser: b, email: old, device } = await withPasskey();
	const email = someone();
	const { codeId } = await b.address.askAddress({ email });
	const code = await fromMail(email);
	const plain = async () => (await b.address.listAddresses({})).addresses;
	expect(await plain()).toHaveLength(1);
	// Of somebody else it is worth nothing.
	const { browser: other } = await newPerson(site);
	await refused(other.address.confirmAddress({ codeId, code }), Code.NotFound);
	await b.address.confirmAddress({ codeId, code });
	const added = (await plain()).find((a) => a.email === email)!;
	await b.address.setPrimaryAddress({ id: added.id });
	expect((await b.me.getMe({})).me!.email).toBe(email);
	const before = (await plain()).find((a) => a.email === old)!;
	await refused(b.address.removeAddress({ id: added.id }), Code.FailedPrecondition);
	await b.address.removeAddress({ id: before.id });
	expect((await plain()).find((a) => a.email === old)!.recoveryUntil).toBeTruthy();
	// Both are told of all of it.
	for (const to of [email, old]) {
		const subjects = (await mailsTo(to, 4)).map((m) => m.Subject);
		expect(subjects).toEqual(expect.arrayContaining(['An address was removed', 'Your primary address was changed', 'An address was added']));
	}
	await touch(b, device);
});

it('leaving ends everything, and an administrator can bring somebody back', async () => {
	const admin = await newAdmin();
	const { browser: bob, ...who } = await newPerson(site);
	const { id } = (await bob.me.getMe({})).me!;
	await bob.me.leave({});
	await refused(bob.me.getMe({}), Code.Unauthenticated);
	await refused(signedIn(who, site), Code.FailedPrecondition);
	const { person, leavingSince } = await admin.browser.people.getPerson({ id });
	expect([person!.leaving, !!leavingSince]).toEqual([true, true]);
	await admin.browser.people.bringBackPerson({ id });
	await signedIn(who, site);
	await refused(admin.browser.me.leave({}), Code.FailedPrecondition);
});

it('the log shows who, when, from where and what (US7.1), and to others only their own (US7.2)', async () => {
	const admin = await newAdmin();
	const b = admin.browser;
	const { browser: bob } = await newPerson(site);
	const { id } = (await bob.me.getMe({})).me!;
	const adminId = (await b.me.getMe({})).me!.id;
	const { id: family } = await b.people.addGroup({ name: `family ${crypto.randomUUID()}` });
	const { version } = await b.people.getPerson({ id });
	await b.people.setGroups({ id, version, groupIds: [family] });

	const { entries } = await b.log.listEntries({ accountId: id });
	expect(entries[0]).toMatchObject({
		by: { case: 'person', value: adminId },
		byName: 'Person',
		address: b.headers['X-Forwarded-For'],
		action: 'account.set_groups',
		object: `account:${id}`,
		before: '',
		after: `group:${family}`
	});
	expect(entries.map((e) => e.action)).toEqual(['account.set_groups', 'session.start', 'account.create']);
	const older = await b.log.listEntries({ accountId: id, before: entries[0]!.number });
	expect(older.entries).toEqual(entries.slice(1));

	// Bob sees the same about himself, but not where the administrator sits.
	const own = (await bob.log.listOwnEntries({})).entries;
	expect(own.map((e) => [e.action, e.address])).toEqual([
		['account.set_groups', ''],
		['session.start', bob.headers['X-Forwarded-For']],
		['account.create', '']
	]);
	await refused(bob.log.listEntries({}), Code.PermissionDenied);
	const none = await b.log.listEntries({ action: 'group.', accountId: id });
	expect(none.entries).toEqual([]);
});

it('an administrator can try whether mail works', async () => {
	const { browser: b } = await newAdmin();
	const { server, from } = await b.mail.getMailSettings({});
	expect([server, from]).toEqual([expect.stringContaining(':'), 'Idp <idp@example.test>']);
	const to = someone();
	await b.mail.sendTestMail({ to });
	expect((await mailsTo(to))[0]!.Subject).toBe('Test mail');
	await refused(b.mail.sendTestMail({ to: 'nobody' }), Code.InvalidArgument);
	const { browser: other } = await newPerson(site);
	await refused(other.mail.sendTestMail({ to }), Code.PermissionDenied);
});
