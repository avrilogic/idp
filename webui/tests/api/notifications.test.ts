// What comes, and how (specs/015-notifications). The daily mail and the turns
// of several processes are in backend/crates/server/src/notification/pg.rs and
// backend/crates/server/tests/two_processes.rs.
import { Code } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { NotificationKind as Kind } from '../../src/lib/gen/idp/v1/notification_pb.js';
import { MailWay, WaysPreset } from '../../src/lib/gen/idp/v1/ways_pb.js';
import { Browser, fromMail, mailsTo, newPerson, newTo, NEW_BROWSER, refused, signedIn } from './client.js';

/** Gives an account a second address. */
async function second(b: Browser) {
	const email = `s-${crypto.randomUUID()}@example.test`;
	const { codeId } = await b.address.askAddress({ email });
	await b.address.confirmAddress({ codeId, code: await fromMail(email) });
	const { addresses } = await b.address.listAddresses({});
	return { email, id: addresses.find((a) => a.email === email)!.id };
}

it('tells it in the list, and what guards the account by mail as well', async () => {
	const { browser: b, email } = await newPerson();
	await b.factor.setPassword({ password: 'cows eat 42 batteries' });
	const [mail] = await mailsTo(email);
	expect(mail!.Subject).toBe('Your password was changed');
	// The same twice: with colours, and for whoever wants none.
	for (const part of [mail!.Text, mail!.HTML]) {
		expect(part).toContain('Your account has a new password.');
		expect(part).toContain('/account#ways');
	}
	expect(mail!.HTML).not.toMatch(/<img|<script|url\(/);

	const { entries, count } = await b.notification.listNotifications({});
	expect(count).toBe(1n);
	expect(entries).toMatchObject([{ kind: Kind.ACCOUNT, title: 'Your password was changed', target: '/account#ways', read: false }]);
	expect((await b.notification.markRead({ ids: [entries[0]!.id] })).count).toBe(0n);
	expect(await newTo(b)).toEqual([]);
	expect((await b.notification.listNotifications({ administration: true })).entries).toEqual([]);

	// Somebody else sees nothing of it, and nobody without a session.
	const other = (await newPerson()).browser;
	expect(await newTo(other)).toEqual([]);
	await refused(new Browser().notification.lookAtBell({}), Code.Unauthenticated);
});

it('lets people choose the way, but not switch off what guards the account', async () => {
	const { browser: b } = await newPerson();
	const { preset, ways } = await b.notification.getWays({});
	expect(preset).toBe(WaysPreset.QUIET);
	expect(ways.filter((w) => !w.administration).map((w) => [w.kind, w.mail])).toEqual([
		[Kind.KEYS, MailWay.DAILY],
		[Kind.ASKS, MailWay.AT_ONCE],
		[Kind.ANSWERS, MailWay.AT_ONCE]
	]);
	for (const kind of [Kind.ACCOUNT, Kind.SIGN_IN, Kind.MACHINE]) {
		await refused(b.notification.chooseWay({ kind, listed: true, mail: MailWay.NEVER }), Code.FailedPrecondition);
	}
	await refused(b.notification.chooseWay({ kind: Kind.KEYS, listed: false, mail: MailWay.NEVER }), Code.FailedPrecondition);
	const own = await b.notification.chooseWay({ kind: Kind.ANSWERS, listed: true, mail: MailWay.NEVER });
	expect(own.preset).toBe(WaysPreset.OWN);
	expect(own.ways.map((w) => w.mail)).toContain(MailWay.NEVER);
	const all = await b.notification.choosePreset({ preset: WaysPreset.ALL });
	expect(new Set(all.ways.map((w) => w.mail))).toEqual(new Set([MailWay.AT_ONCE]));
	expect((await b.log.listOwnEntries({})).entries[0]).toMatchObject({ action: 'notifications.choose' });
});

/** T15: whoever took one mailbox must not be the only one who is told. */
it('writes to one address, and to all of them when the way in changes', async () => {
	const { browser: b, ...who } = await newPerson();
	const { email, id } = await second(b);
	expect((await b.address.listAddresses({})).addresses.map((a) => [a.email, a.mails])).toEqual([
		[who.email, true],
		[email, false]
	]);
	await b.address.setMailAddress({ id });
	const told = 'Your mails go to another address';
	for (const to of [who.email, email]) expect((await mailsTo(to, 1, `subject:"${told}"`)).length).toBe(1);
	expect((await b.address.listAddresses({})).addresses.map((a) => [a.primary, a.mails])).toEqual([
		[true, false],
		[false, true]
	]);

	await signedIn(who);
	const browser = `subject:"${NEW_BROWSER}"`;
	await mailsTo(email, 1, browser);
	await b.factor.setPassword({ password: 'cows eat 42 batteries' });
	const changed = 'subject:"Your password was changed"';
	for (const to of [who.email, email]) await mailsTo(to, 1, changed);
	expect(await mailsTo(who.email, 0, browser), 'an ordinary sign-in').toEqual([]);

	// One kind may go elsewhere without changing the others.
	const { addresses } = await b.address.listAddresses({});
	const first = addresses.find((a) => a.primary)!.id;
	const { preset, ways } = await b.notification.chooseWay({ kind: Kind.KEYS, listed: true, mail: MailWay.DAILY, addressId: first });
	expect(preset).toBe(WaysPreset.QUIET);
	expect(ways.map((w) => w.addressId).filter(Boolean)).toEqual([first]);
	const strange = (await second((await newPerson()).browser)).id;
	await refused(b.address.setMailAddress({ id: strange }), Code.NotFound);
});
