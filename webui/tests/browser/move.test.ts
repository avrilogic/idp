// An account that somebody had in a program is connected with one here, in a
// real browser (specs/003-accounts-from-services).
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import { fromMail, idp, newAccount } from '../api/client.js';
import { call, challenge, register } from '../api/program.js';
import { Chrome } from './chrome.js';
import { looker } from './looker.js';

const site = inject('otherUrl');
let b: Chrome;
const { size, whole, wear, check } = looker(() => b);
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

it('lets a program hand accounts over, and connects one in every look', async () => {
	// Something that answers, so that the last address can be read.
	const back = `${site}/healthz`;
	const wiki = await register({ everybody: true, redirect: back }, site);
	const admin = await newAccount({ name: 'Ada' }, site);
	await idp('account give-admin', { email: admin.email }, site);
	await b.open(`${site}/signin`);
	await b.fill('E-mail', admin.email);
	await b.fill('Password', admin.password);
	await b.click('Sign in');
	await b.sees('How you sign in');
	await b.click('More for the password');
	await b.click('Type it only here');
	await b.sees('You type it only here');
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.open(`${site}/admin/programs/${wiki.id}`);
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');
	await b.sees('No accounts here are connected with it');
	await b.click('It may hand over accounts that it had itself, and take them back', true);
	await b.picture('move-1-settings');
	await b.click('Save settings');
	await b.click('Confirm with a passkey');
	await b.sees('saved');

	const starts = async (email: string) => {
		const asks = { redirect_uri: back, scope: 'openid email', response_type: 'code', state: 's', code_challenge: challenge, code_challenge_method: 'S256' };
		const its = { client_id: wiki.id, client_secret: wiki.secret, idp_purpose: 'move', move_email: email, move_name: 'Ada Example' };
		const { body } = await call('par', { ...its, ...asks }, site);
		return `${site}/oauth/authorize?${new URLSearchParams({ client_id: wiki.id, request_uri: String(body.request_uri) })}`;
	};
	const wrong: string[] = [];
	const step = async (what: string) => {
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${what}, ${width}`)));
			await whole(`move-${what}-${width}`, width);
		}
	};
	const email = `ada.${randomUUID().slice(0, 8)}@example.test`;
	const at = await starts(email);
	for (const { id } of looks) {
		await wear(id, at, 'This account opens the account');
		await step(`2-signed-in-${id}`);
	}
	await b.send('Network.clearBrowserCookies');
	for (const { id } of looks) {
		await wear(id, await starts(email), 'You sign in here from now on');
		await step(`3-signed-out-${id}`);
	}
	await b.click(`Open one with ${email}`);
	await b.sees('We sent a code to');
	await b.click('Code from the mail', true);
	await b.send('Input.insertText', { text: await fromMail(email) });
	await b.click('Continue');
	await b.fill('Your name', 'Ada Example');
	await b.fill('Password, at least 15 characters', 'horses eat 42 batteries');
	await step('4-name');
	await b.run(`document.querySelector('form').requestSubmit()`);
	await b.at('/healthz');
	expect(await b.run('new URLSearchParams(location.search).get("code")')).toBeTruthy();
	expect(wrong).toEqual([]);
	expect(b.complaints).toEqual([]);
}, 120_000);
