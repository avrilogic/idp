// From an invitation to an account, and back into it, in a real browser.
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { fromMail, idp, newAccount } from '../api/client.js';
import { Chrome } from './chrome.js';

const site = inject('otherUrl');
const LONG = 'horses eat 42 batteries';
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

const phone = (on: boolean) =>
	on
		? b.send('Emulation.setDeviceMetricsOverride', { width: 380, height: 800, deviceScaleFactor: 1, mobile: true })
		: b.send('Emulation.clearDeviceMetricsOverride');

it('invites somebody, who opens an account, adds an address and comes back by mail', async () => {
	const { email, password } = await newAccount({ name: 'Ada' }, site);
	const guest = `p-${randomUUID()}@example.test`;
	await idp('account give-admin', { email }, site);
	await b.open(`${site}/signin`);
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.sees('Cannot sign in?');
	await b.picture('join-0-signin');
	await b.click('Sign in');
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.open(`${site}/admin/people`);
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');
	await b.click('Invite');
	await b.fill('E-mail', guest);
	await b.click('Send the invitation');
	await b.sees('Open invitations');
	await b.picture('join-1-people');
	await b.click('Settings');
	await b.sees('Anybody may open an account');
	await b.picture('join-2-settings');
	await b.click('Send');
	await b.sees('The mail server took a mail');
	await b.click('Log');
	await b.sees('invited somebody');
	await b.picture('join-3-log');
	await phone(true);
	await b.picture('join-3-log-phone');
	await phone(false);
	await b.click('Account');
	await b.click('Sign out');

	const token = await fromMail(guest);
	await b.open(`${site}/join#${token}`);
	await b.sees('You are invited to Second');
	await b.picture('join-4-invited');
	await b.click('Send me the code');
	await b.sees('We sent a code to');
	await b.fill('Code from the mail', await fromMail(guest, 2));
	await b.click('Continue');
	await b.fill('Your name', 'Bob');
	await b.fill('Password, at least 15 characters', LONG);
	await b.picture('join-5-account');
	await b.click('Open the account');
	await b.sees('How you sign in');
	await b.click('Add an address');
	const second = `p-${randomUUID()}@example.test`;
	await b.fill('New address', second);
	await b.click('Send a code');
	await b.sees('We sent a code to');
	await b.fill('Code from the mail', await fromMail(second));
	await b.picture('join-6-address');
	await b.click('Add the address');
	await b.sees('Address added');
	await b.picture('join-7-account');
	await b.click('Show all');
	await b.sees('added an address');
	await b.picture('join-8-own-log');
	await b.click('Account');
	await b.sees('How you sign in');
	await b.click('Account');
	await b.click('Sign out');

	await b.click('Cannot sign in?');
	await b.fill('E-mail', guest);
	await b.click('Send me a link');
	await b.sees('a mail is on its way');
	await b.picture('join-9-sent');
	await b.open(`${site}/recover#${await fromMail(guest, 4)}`);
	await b.sees('Set a new password');
	await b.fill('New password, at least 15 characters', `${LONG} again`);
	await phone(true);
	await b.picture('join-10-recover-phone');
	await b.click('Save and sign in');
	await b.sees('How you sign in');
	await b.picture('join-11-account-phone');
	expect(b.complaints).toEqual([]);
});
