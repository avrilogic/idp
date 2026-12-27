// What helps when nobody gets in any more (FR-074): commands on the machine.
// That everybody is signed out is a test of the store (account/pg.rs): here it
// would end the other tests.
import { Code } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { Browser, EMERGENCY, idp, mailsTo, newPerson, refused, withHost } from './client.js';
import { Device } from './device.js';
import { addPasskey, newAdmin, site, touch, wantsProof } from './protected.js';

/** What stands behind the # of the link. */
const tokenOf = (said: string) => said.match(/\/emergency#(\S+)/)![1]!;

it('lets an administrator in who lost everything, as far as a new passkey', async () => {
	const [admin, other] = [await newAdmin(), await newAdmin()];
	const token = tokenOf(await idp('emergency sign-in', { email: admin.email }, site));
	const b = new Browser(site);
	const enter = async () => b.signIn.tryEmergencyLink({ attempt: (await b.signIn.beginAttempt({})).attempt, token });
	await enter();
	expect((await b.me.getMe({})).me!.email).toBe(admin.email);
	await wantsProof(b.people.listPeople({}));
	const device = new Device(site);
	await addPasskey(b, device, 'New phone');
	await wantsProof(b.people.listPeople({}));
	await touch(b, device);
	await b.people.listPeople({});
	await refused(enter(), Code.NotFound);

	// The others hear of it, and it is in the log.
	const [mail] = await mailsTo(other.email, 1, EMERGENCY);
	expect(mail!.Text).toContain('made a link');
	expect(mail!.Text).not.toContain(token);
	const { entries } = await b.log.listEntries({ action: 'emergency.' });
	const id = (await b.me.getMe({})).me!.id;
	expect(entries.some((e) => e.action === 'emergency.link' && e.object === `account:${id}`)).toBe(true);
});

it('makes no such link for others', async () => {
	const { email } = await newPerson(site);
	await expect(idp('emergency sign-in', { email }, site)).rejects.toThrow('for administrators only');
});

it('replaces the signing keys at once', async () => {
	const host = `id-${crypto.randomUUID()}.test`;
	await idp('tenant create', { name: 'T' }, `http://${host}`);
	const kids = async () => (JSON.parse((await withHost(host, '/oauth/keys')).text).keys as { kid: string }[]).map((k) => k.kid);
	const before = await kids();
	await expect(idp('keys rotate', {}, `http://${host}`)).rejects.toThrow('add --now');
	expect(await kids()).toEqual(before);
	await idp('keys rotate', { now: true }, `http://${host}`);
	const after = await kids();
	expect(after).toHaveLength(2);
	expect(after.filter((k) => before.includes(k))).toEqual([]);
});
