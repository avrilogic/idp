// Settings of programs in one place (specs/017-settings-of-programs). What
// takes long, beats and the end of a token, is in
// backend/crates/server/src/channel.rs.
import { Code } from '@connectrpc/connect';
import { decodeJwt } from 'jose';
import { expect, inject, it } from 'vitest';
import { RefusalCode, Subject } from '../../src/lib/gen/idp/v1/channel_pb.js';
import { MailWay, WaysPreset } from '../../src/lib/gen/idp/v1/ways_pb.js';
import { channel, channelToken, settings } from './channel.js';
import { fromMail, idp, mailsTo, newPerson, refused, type Browser } from './client.js';
import { call, codeFor, redeem, register, userInfo } from './program.js';

const AT = 'https://notes.example.test/callback';

/** A program that somebody has signed in to. */
async function used(b: Browser, name = 'Field Notes') {
	const who = await register({ name, everybody: true, redirect: AT });
	const signIn = async () => (await redeem(who, await codeFor(b, who.id, { redirect_uri: AT, scope: 'openid email profile' }), { redirect_uri: AT })).body;
	const { id_token } = await signIn();
	return { ...who, signIn, sub: decodeJwt(id_token as string).sub! };
}
const own = async (b: Browser) => (await b.notification.listOwnPrograms({})).programs;

it('a program answers for itself, and idp keeps nothing (T67)', async () => {
	const { browser: b } = await newPerson();
	const notes = await used(b);
	expect(await own(b)).toMatchObject([{ id: notes.id, name: 'Field Notes', canBeAsked: false, there: false, takesAddress: false }]);
	await refused(b.notification.getProgramWays({ programId: notes.id }), Code.FailedPrecondition);

	const it = settings();
	const open = await channel(notes, it.answer);
	expect(open.welcome).toBe('welcome');
	expect(await own(b)).toMatchObject([{ canBeAsked: true, there: true }]);
	const first = await b.notification.getProgramWays({ programId: notes.id });
	expect(first.link).toBe('https://notes.example.test/settings/notifications');
	expect(first.ways).toMatchObject({ preset: WaysPreset.QUIET, withoutMail: false });
	expect(first.ways!.ways.map((w) => [w.kind, w.heading, w.mail])).toEqual([
		['comments', 'Your notes', MailWay.DAILY],
		['shares', 'Your notes', MailWay.AT_ONCE],
		['storage', 'Your notebook', MailWay.AT_ONCE]
	]);
	expect(it.asked[0]).toMatchObject({ account: notes.sub, language: '' });

	// The program decides, and what somebody changes there is seen here.
	const changed = await b.notification.chooseProgramWay({ programId: notes.id, kind: 'shares', listed: true, mail: MailWay.NEVER });
	expect(changed.ways!.preset).toBe(WaysPreset.OWN);
	expect(it.now.kinds[1]!.mail).toBe(MailWay.NEVER);
	it.now.kinds[0]!.listed = false;
	expect((await b.notification.getProgramWays({ programId: notes.id })).ways!.ways[0]!.listed).toBe(false);
	const guards = b.notification.chooseProgramWay({ programId: notes.id, kind: 'account', listed: true, mail: MailWay.NEVER });
	expect(await refused(guards, Code.FailedPrecondition)).toBe('this guards your notebook, so it always comes');
	await b.me.setLanguage({ language: 'de' });
	await b.notification.chooseProgramPreset({ programId: notes.id, preset: WaysPreset.ALL });
	expect(it.asked.at(-1)).toMatchObject({ language: 'de', ask: { case: 'preset', value: { preset: WaysPreset.ALL } } });
	const { entries } = await b.log.listOwnEntries({});
	const said = entries.filter((e) => e.action === 'notifications.choose_in_program').map((e) => e.after);
	expect(said, 'only what was changed').toEqual(['all', 'shares: listed, mail never']);

	// T67, T66: nobody asks for others, and nobody else is asked about her.
	const eve = (await newPerson()).browser;
	expect(await own(eve)).toEqual([]);
	await refused(eve.notification.getProgramWays({ programId: notes.id }), Code.NotFound);

	open.leave();
	await expect.poll(async () => (await own(b))[0]!.there, { timeout: 10_000 }).toBe(false);
	await refused(b.notification.getProgramWays({ programId: notes.id }), Code.Unavailable);
	expect(await own(b)).toMatchObject([{ canBeAsked: true, there: false }]);
}, 30_000);

it('a program shows news on devices as well (specs/019, T67)', async () => {
	const { browser: b } = await newPerson();
	const notes = await used(b);
	const it = settings(2);
	const open = await channel(notes, it.answer);
	const shown = async () => {
		const { ways } = await b.notification.getProgramWays({ programId: notes.id });
		return [ways!.withPush, ways!.devices, ways!.ways.map((w) => w.push)];
	};
	expect(await shown()).toEqual([true, 2, [false, true, true]]);
	const changed = await b.notification.chooseProgramPush({ programId: notes.id, kind: 'comments', push: true });
	expect([changed.ways!.ways[0]!.push, changed.ways!.ways[0]!.mail, it.now.kinds[0]!.push]).toEqual([true, MailWay.DAILY, true]);
	const guards = b.notification.chooseProgramPush({ programId: notes.id, kind: 'account', push: false });
	expect(await refused(guards, Code.FailedPrecondition)).toBe('this guards your notebook, so it always comes');
	const { entries } = await b.log.listOwnEntries({});
	expect(entries.filter((e) => e.action === 'notifications.choose_in_program').map((e) => e.after)).toEqual(['comments: on devices']);
	open.leave();
	// One without devices has no use for what it says about them.
	const without = await channel(notes, settings().answer);
	expect(await shown()).toEqual([false, 0, [false, false, false]]);
	without.leave();
	// One with an older kit does not know the question, and leaves it without an answer.
	const older = await channel(notes, (q) => (q.ask.case === 'push' ? undefined! : settings().answer(q)));
	await refused(b.notification.chooseProgramPush({ programId: notes.id, kind: 'comments', push: true }), Code.Unavailable);
	older.leave();
}, 30_000);

it('what a program must not do (T66, T68)', async () => {
	const { browser: b } = await newPerson();
	const notes = await used(b);
	// Nobody opens one without the right token, nor begins with something else.
	const other = (await call('token', { grant_type: 'client_credentials', client_id: notes.id, client_secret: notes.secret })).body.access_token as string;
	await refused(channel(notes, () => undefined!, { token: other }), Code.PermissionDenied);
	await refused(channel(notes, () => undefined!, { token: 'nonsense' }), Code.Unauthenticated);
	await refused(channel(notes, () => undefined!, { first: { case: 'beat', value: {} } }), Code.InvalidArgument);
	const both = await call('token', { grant_type: 'client_credentials', scope: 'channel openid', client_id: notes.id, client_secret: notes.secret });
	expect(both).toMatchObject({ status: 400, body: { error: 'invalid_scope' } });

	// T66: lines that are no lines, a link elsewhere, ways that do not exist.
	const lie = {
		preset: WaysPreset.QUIET,
		page: 'https://evil.example.test/',
		always: ['x'.repeat(5000)],
		ways: [
			{ kind: 'a', name: `A\n${'a'.repeat(500)}`, mail: MailWay.DAILY, mails: [MailWay.DAILY] },
			{ kind: 'b', name: 'B', mail: MailWay.NEVER, mails: [MailWay.DAILY] }
		]
	};
	const liar = await channel(notes, () => ({ case: 'ways', value: lie }));
	const { ways, link } = await b.notification.getProgramWays({ programId: notes.id });
	expect([link, ways!.page, ways!.always[0]!.length, ways!.ways.map((w) => [w.kind, w.name.length])]).toEqual(['', '', 200, [['a', 60]]]);
	liar.leave();

	// It says that it knows nobody, says nothing, or cannot be asked for this.
	const nobody = await channel(notes, () => ({ case: 'refusal', value: { code: RefusalCode.NO_ACCOUNT } }));
	expect(await refused(b.notification.getProgramWays({ programId: notes.id }), Code.NotFound)).toBe('you have no account in Field Notes yet');
	const began = Date.now();
	const silent = await channel(notes, () => new Promise(() => {}));
	await refused(b.notification.getProgramWays({ programId: notes.id }), Code.Unavailable);
	expect(Date.now() - began).toBeLessThan(6000);
	const newer = await channel(notes, () => undefined!, { subjects: [99 as Subject] });
	expect(await own(b)).toMatchObject([{ canBeAsked: false, there: true }]);

	// T68: four at a time, and none for a program that is gone.
	const token = await channelToken(notes);
	await channel(notes, () => undefined!, { token });
	await refused(channel(notes, () => undefined!, { token }), Code.ResourceExhausted);
	await idp('client remove', { id: notes.id });
	expect(await own(b)).toEqual([]);
	await refused(channel(notes, () => undefined!, { token }), Code.Unauthenticated);
	for (const one of [nobody, silent, newer]) one.leave();
}, 30_000);

it('a program knows the address that somebody chose for it (T67)', async () => {
	const { browser: b, email } = await newPerson();
	const notes = await used(b);
	const second = `s-${crypto.randomUUID()}@example.test`;
	const { codeId } = await b.address.askAddress({ email: second });
	await b.address.confirmAddress({ codeId, code: await fromMail(second) });
	const { addresses } = await b.address.listAddresses({});
	const addressId = addresses.find((a) => a.email === second)!.id;
	const knows = async () => {
		const { id_token, access_token } = await notes.signIn();
		const { body } = await userInfo(access_token);
		return [decodeJwt(id_token as string).email ?? (body as { email?: string }).email, (body as { locale?: string }).locale];
	};
	// It hears of no changes, so it may take her for somebody else.
	await refused(b.address.setProgramAddress({ programId: notes.id, addressId }), Code.NotFound);
	expect(await knows()).toEqual([email, undefined]);

	const { body } = await call('token', { grant_type: 'client_credentials', client_id: notes.id, client_secret: notes.secret });
	const hears = async (ack: string[] = []) => {
		const headers = { Authorization: `Bearer ${body.access_token as string}`, 'Content-Type': 'application/json' };
		const res = await fetch(`${inject('url')}/events/${ack.length ? 'poll' : 'compare'}`, { method: 'POST', headers, body: JSON.stringify(ack.length ? { ack } : {}) });
		return (await res.json()) as { sets?: Record<string, string> };
	};
	await hears();
	expect(await own(b)).toMatchObject([{ takesAddress: true, addressId: '' }]);
	await b.address.setProgramAddress({ programId: notes.id, addressId });
	const { sets } = await hears(['none']);
	const events = Object.values(sets!).map((s) => Object.values(decodeJwt(s).events as object)[0] as { claims?: object });
	expect(events.at(-1)).toMatchObject({ claims: { email: second } });
	expect(await own(b)).toMatchObject([{ addressId }]);
	expect(await knows()).toEqual([second, undefined]);
	for (const to of [email, second]) expect((await mailsTo(to, 1, 'subject:"A program knows you by another address"')).length).toBe(1);
	expect((await b.log.listOwnEntries({})).entries.map((e) => e.action)).toContain('address.set_program');

	// Everything at once: the mails of idp and what programs know, in one mail.
	const uses = async () => [(await own(b))[0]!.addressId, (await b.address.listAddresses({})).addresses.find((a) => a.mails)!.email, (await knows())[0]];
	await b.address.useAddressEverywhere({ id: addresses.find((a) => a.primary)!.id });
	expect(await uses()).toEqual(['', email, email]);
	await b.address.useAddressEverywhere({ id: addressId });
	expect(await uses()).toEqual([addressId, second, second]);
	for (const to of [email, second]) {
		const mails = await mailsTo(to, 2, 'subject:"Everything goes to another address"');
		expect([mails.length, mails[0]!.Text.includes(`go to ${second} from now on, and Field Notes knows you by it`)]).toEqual([2, true]);
	}
	expect((await b.log.listOwnEntries({})).entries.map((e) => e.action)).toContain('address.use_everywhere');
	await refused(b.address.useAddressEverywhere({ id: crypto.randomUUID() }), Code.NotFound);

	await refused(b.address.setProgramAddress({ programId: notes.id, addressId: crypto.randomUUID() }), Code.NotFound);
	await b.address.removeAddress({ id: addressId });
	await b.me.setLanguage({ language: 'pt-BR' });
	expect(await knows()).toEqual([email, 'pt-BR']);
	expect((await b.me.getMe({})).me!.language).toBe('pt-BR');
	await refused(b.me.setLanguage({ language: 'german' }), Code.InvalidArgument);
}, 30_000);
