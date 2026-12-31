// The bell, the page with everything, and what comes on which way
// (specs/015-notifications), in every look.
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import { WaysPreset } from '../../src/lib/gen/idp/v1/ways_pb.js';
import { fieldNotes, inDays, reading } from '../api/agent.js';
import { channel, settings } from '../api/channel.js';
import { fromMail, idp, newAccount, signedIn } from '../api/client.js';
import { codeFor, redeem, register } from '../api/program.js';
import { Chrome } from './chrome.js';
import { looker } from './looker.js';

const site = inject('otherUrl');
let b: Chrome;
const { size, whole, wear, check } = looker(() => b);
beforeAll(async () => {
	b = await Chrome.start();
});
afterAll(() => b?.close());

it('shows what is new, and lets people choose how it comes', async () => {
	const mark = randomUUID().slice(0, 4);
	const [notes, ada] = await Promise.all([fieldNotes(site), newAccount({ name: 'Ada Example', email: `ada.${mark}@example.test` }, site)]);
	await notes.lets(ada.email);
	const there = await signedIn(ada, site);
	const second = `ada.${mark}@mail.example.test`;
	const { codeId } = await there.address.askAddress({ email: second });
	await there.address.confirmAddress({ codeId, code: await fromMail(second) });
	const limits = [reading(notes.id)];
	const { key } = await there.agent.makeKey({ name: 'Homework helper', agent: true, until: inDays(90), limits });
	for (const name of ['Backup script', 'Weather station']) await there.agent.makeKey({ name, agent: false, limits });
	const wish = { program: notes.id, action: 'page.edit', why: 'to correct three typos' };
	const asked = await fetch(`${site}/agents/wish`, { method: 'POST', headers: { Authorization: `Bearer ${key}` }, body: JSON.stringify(wish) });
	expect(asked.status).toBe(202);
	await idp('account give-admin', { email: ada.email }, site);

	await size(1280);
	await b.open(`${site}/account`);
	await b.fill('E-mail', ada.email);
	await b.fill('Password', ada.password);
	await b.click('Sign in');
	await b.sees('Where you are signed in');
	const wrong: string[] = [];
	const count = () => b.run<string>(`document.querySelector('header .bell-count')?.textContent ?? ''`);
	// The address, three keys, the right to administer, this browser, and the wish.
	await b.until('the number at the bell', async () => (await count()) === '7');
	for (const { id } of looks) {
		// So high that nothing of the panel is out of sight.
		await size(1280, 2000);
		await wear(id, `${site}/account`, 'Where you are signed in');
		await b.click('Notifications, 7 new');
		await b.sees('Homework helper asks you for something');
		await b.sees('3 times');
		// It comes in growing.
		await b.run(`Promise.all(document.querySelector('[data-slot=popover-content]').getAnimations().map((a) => a.finished)).then(() => null)`);
		wrong.push(...(await check(`${id}, bell`, '[data-slot=popover-content]')));
		await b.picture(`notifications-bell-${id}`);
		for (const [name, until] of [
			['notifications', 'Kept for 90 days'],
			['account/notifications', 'Always by mail, at once']
		] as const) {
			await wear(id, `${site}/${name}`, until);
			for (const width of [1280, 360]) {
				await size(width);
				wrong.push(...(await check(`${id}, ${name}, ${width}`)));
				await whole(`${name.replace('/', '-')}-${id}-${width}`, width);
			}
		}
	}
	await wear('pass', `${site}/notifications`, 'Kept for 90 days', 'dark');
	await whole('notifications-dark', 1280);
	await wear('pass', `${site}/account/notifications`, 'Always by mail', 'light');
	expect(wrong).toEqual([]);

	// One kind to another address, less by mail, and mails to the second one.
	await size(1280);
	await b.click('Keys and apps, to which address');
	await b.choose(second);
	const ways = async () => (await there.notification.getWays({})).ways;
	const { addresses } = await there.address.listAddresses({});
	const other = addresses.find((a) => a.email === second)!.id;
	await b.until('the address of the keys', async () => (await ways())[0]!.addressId === other);
	await b.click('Answers to your reports, by mail');
	await b.choose('Never');
	await b.until('no mails with answers', async () => (await ways())[2]!.mail === 3);
	await b.click('Where mails go');
	await b.choose(second);
	await b.sees('Mails go there from now on');
	expect((await there.address.listAddresses({})).addresses.find((a) => a.mails)!.email).toBe(second);

	// Seen, one by one and all at once. The wish waits for its answer.
	await b.open(`${site}/account`);
	await b.click('Notifications, 8 new');
	await b.click('That was me');
	await b.until('one less', async () => (await count()) === '7');
	await b.click('Mark all as read');
	await b.until('the wish alone', async () => (await count()) === '1');
	await b.click('Say no');
	await b.until('nothing new', async () => (await count()) === '');
	await b.open(`${site}/account`);
	await b.sees('Where you are signed in');
	await b.click('Notifications');
	await b.sees('Nothing new');
	await b.picture('notifications-nothing');
	await b.click('Show what you have read');
	await b.at('/notifications');
	await b.click('Show all 3: A key was made for your account');
	await b.sees('Weather station');
	expect(b.complaints).toEqual([]);
}, 120_000);

it('lets people set what their programs tell them (specs/017)', async () => {
	const mark = randomUUID().slice(0, 4);
	const ada = await newAccount({ name: 'Ada Example', email: `ada.${mark}@example.test` }, site);
	const there = await signedIn(ada, site);
	const second = `ada.${mark}@mail.example.test`;
	const { codeId } = await there.address.askAddress({ email: second });
	await there.address.confirmAddress({ codeId, code: await fromMail(second) });
	const programs: Record<string, { id: string; secret?: string }> = {};
	for (const name of ['Digest', 'Field Notes', 'Lending Library']) {
		const redirect = `https://${name.toLowerCase().replace(' ', '-')}.example.test/callback`;
		const p = await register({ name, everybody: true, redirect }, site);
		await redeem(p, await codeFor(there, p.id, { redirect_uri: redirect, scope: 'openid email profile' }), { redirect_uri: redirect }, site);
		programs[name] = p;
	}
	const notes = programs['Field Notes']!;
	const { access_token } = (await (
		await fetch(`${site}/oauth/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'client_credentials', client_id: notes.id, client_secret: notes.secret! }) })
	).json()) as { access_token: string };
	await fetch(`${site}/events/compare`, { method: 'POST', headers: { Authorization: `Bearer ${access_token}`, 'Content-Type': 'application/json' }, body: '{}' });
	// It shows news on devices as well (specs/019), and Digest does not.
	const it = settings(2);
	await channel(notes, it.answer, { url: site });
	const digest = settings();
	(await channel(programs['Digest']!, digest.answer, { url: site })).leave();
	const away = async () => !(await there.notification.listOwnPrograms({})).programs.find((p) => p.name === 'Digest')!.there;
	await b.until('Digest to be away', away);

	await size(1280);
	await b.send('Network.clearBrowserCookies');
	await b.open(`${site}/account`);
	await b.fill('E-mail', ada.email);
	await b.fill('Password', ada.password);
	await b.click('Sign in');
	await b.sees('Where you are signed in');
	const wrong: string[] = [];
	for (const { id } of looks) {
		for (const [name, until] of [
			['', 'Always by mail, at once'],
			[`?of=${notes.id}`, 'Your notebook is moved or deleted'],
			[`?of=${programs['Digest']!.id}`, 'Try again']
		] as const) {
			await wear(id, `${site}/account/notifications${name}`, until);
			const what = name ? (until === 'Try again' ? 'away' : 'program') : 'idp';
			for (const width of [1280, 360]) {
				await size(width);
				wrong.push(...(await check(`${id}, ${what}, ${width}`)));
				await whole(`ways-${what}-${id}-${width}`, width);
			}
		}
	}
	await wear('pass', `${site}/account/notifications?of=${notes.id}`, 'Your notebook is moved', 'dark');
	await whole('ways-program-dark', 1280);
	await wear('pass', `${site}/account/notifications?of=${notes.id}`, 'Your notebook is moved', 'light');
	expect(wrong).toEqual([]);

	await size(1280);
	await b.click('Comments, by mail');
	await b.choose('Never');
	await b.until('no mails with comments', async () => it.now.kinds[0]!.mail === 3);
	await b.click('Comments, in Field Notes');
	await b.until('no comments at all', async () => !it.now.kinds[0]!.listed);
	await b.click('Comments, on your devices');
	await b.until('comments on the devices', async () => it.now.kinds[0]!.push);
	await b.sees('2 of your devices show news of Field Notes.');
	await b.click('The address that Field Notes knows');
	await b.choose(second);
	await b.sees('Field Notes knows you by it from now on');

	// One address for all of them. Both others follow no changes.
	await b.click('The address for everything');
	await b.choose(second);
	await b.sees(`Mails of idp go to ${second}, and Field Notes knows you by it. Digest and Lending Library take no other address from here`);
	await b.picture('ways-one-address');
	await b.click('Use it everywhere');
	await b.sees('Used for everything from now on');
	expect((await there.address.listAddresses({})).addresses.find((a) => a.mails)!.email).toBe(second);

	await b.click('Quiet everywhere');
	await b.sees('Your own choice in Field Notes is replaced. Digest is not reached and stays as before.');
	await b.picture('ways-everywhere');
	await b.click('Do it');
	await b.sees('Done in idp and Field Notes. Digest was not reached and stays as before.');
	expect(it.now.preset).toBe(WaysPreset.QUIET);

	await b.open(`${site}/account`);
	await b.click('Your language');
	await b.choose('Deutsch');
	await b.until('the language', async () => (await there.me.getMe({})).me!.language === 'de');
	expect(b.complaints).toEqual([]);
}, 120_000);
