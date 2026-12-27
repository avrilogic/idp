// An administrator at work, in a real browser (user stories 2 and 3).
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { fromMail, idp, newAccount, signedIn } from '../api/client.js';
import { Chrome } from './chrome.js';

const site = inject('otherUrl');
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

it('lets a group into a new program and gives the right to administer', async () => {
	const [some, { email, password }, bob] = [randomUUID().slice(0, 8), await newAccount({ name: 'Ada' }, site), await newAccount({ name: 'Bob' }, site)];
	await idp('account give-admin', { email }, site);
	await b.open(`${site}/admin`);
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.click('Sign in');
	// The right alone opens nothing (US2.6).
	await b.sees('First protect your account');
	await b.click('To your account');
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.click('Account');
	await b.click('Administration');
	// Signed in with the password alone so far.
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');
	await b.at('/admin');
	await b.sees('What happened last');
	await b.click('People');
	await b.sees('Here last');
	await b.picture('admin-1-people');

	await b.click('Groups');
	await b.click('Add a group');
	await b.fill('Name of the group', `family ${some}`);
	await b.click('Save');
	await b.sees('0 people');
	await b.picture('admin-2-groups');

	await b.click('Health');
	await b.sees('Failed sign-ins');
	await b.picture('admin-2-health');

	await b.click('Programs');
	await b.click('Add a program');
	await b.click('By hand');
	await b.fill('Name', 'Nextcloud');
	await b.fill('Where people go after signing in', 'https://cloud.example.test/callback');
	await b.fill('Where it hears that somebody is signed out', 'https://cloud.example.test/logout');
	await b.fill('Client ID', `nextcloud-${some}`);
	await b.picture('admin-3-new-program');
	await b.click('Add the program');
	await b.sees('Add the program Nextcloud');
	await b.picture('admin-4-confirm');
	await b.click('Confirm with a passkey');
	await b.sees('Client secret');
	await b.picture('admin-5-secret');
	await b.click('Next: who may use it');
	await b.sees('Nobody may use it now.');
	await b.click(`family ${some}`, true);
	await b.click('Save who may use it');
	await b.sees('Saved who may use it');
	expect(await b.run(`document.querySelector('[name=backchannel]').value`)).toBe('https://cloud.example.test/logout');
	await b.picture('admin-6-program');

	const his = await signedIn(bob, site);
	const second = `second-${bob.email}`;
	const { codeId } = await his.address.askAddress({ email: second });
	await his.address.confirmAddress({ codeId, code: await fromMail(second) });

	await b.click('People');
	await b.sees('Here last');
	await b.run(`document.querySelector('[type=search]').focus()`);
	await b.send('Input.insertText', { text: bob.email });
	await b.until('one person', () => b.run<boolean>(`document.querySelectorAll('#accounts li').length === 1`));
	await b.click('Bob');
	await b.click(`family ${some}`, true);
	await b.click('Save groups');
	await b.sees('Groups saved');
	await b.click('Make administrator');
	await b.sees('Make Bob an administrator');
	await b.click('Confirm with a passkey');
	await b.sees('Bob is an administrator');
	await b.click('Suspend');
	await b.sees('Their right to administer goes for good');
	await b.click('Cancel');
	// Of two addresses, somebody has to say which one is surely his.
	const reset = `[...document.querySelectorAll('button')].find((e) => e.textContent.trim() === 'Reset')`;
	expect(await b.run(`${reset}.disabled`)).toBe(true);
	await b.click('Address that is surely theirs');
	await b.choose(bob.email);
	await b.picture('admin-7-person');
	await b.click('Reset');
	await b.sees(`the way back goes to ${bob.email}`);
	await b.click('Confirm with a passkey');
	await b.sees('Bob has been told by mail');
	await b.send('Emulation.setDeviceMetricsOverride', { width: 380, height: 800, deviceScaleFactor: 1, mobile: true });
	await b.picture('admin-8-person-phone');
	await b.open(`${site}/admin/people`);
	await b.sees('Bob');
	await b.picture('admin-9-people-phone');
	expect(b.complaints).toEqual([]);
});
