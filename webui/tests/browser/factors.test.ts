// User story 2 as a person sees it, in a real browser with a device for
// passkeys, under the content policy of the service.
import { afterAll, beforeAll, beforeEach, expect, inject, it } from 'vitest';
import { appCode } from '../api/device.js';
import { idp, newAccount } from '../api/client.js';
import { Chrome } from './chrome.js';

const site = inject('otherUrl');
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
});
beforeEach(() => b.newDevice());
afterAll(() => b?.close());

async function signOut() {
	await b.click('Account');
	await b.click('Sign out');
	await b.at('/signin');
}

it('protects an account and signs in with a touch', async () => {
	const { email, password } = await newAccount({ name: 'Ada' }, site);
	await b.open(`${site}/account`);
	await b.at('/signin');
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.picture('1-signin');
	await b.click('Sign in');
	await b.sees('One step only');
	await b.picture('2-plain');

	await b.click('Add a passkey');
	await b.sees('Your recovery codes');
	await b.picture('3-recovery-codes');
	const codes = await b.run<string[]>(`[...document.querySelectorAll('[role=dialog] li')].map((l) => l.textContent)`);
	expect(codes).toHaveLength(10);
	await b.click('I have them');
	await b.sees('Protected');
	await b.sees('10 left');

	// The password opens nothing alone.
	await signOut();
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.click('Sign in');
	await b.sees('Recovery code');
	await b.picture('4-something-missing');
	await b.click('Use a passkey');
	await b.at('/account');

	// An app; the passkey was a moment ago, so nobody is asked again.
	await b.click('Add an app');
	await b.sees('Scan this');
	await b.picture('5-app');
	const secret = await b.run<string>(`document.querySelector('[role=dialog] code').textContent.replaceAll(' ', '')`);
	await b.fill('Code from the app', appCode(secret, -1));
	await b.click('Switch it on');
	await b.sees('App added');

	// Signed in with a code for the drawer and nothing else.
	await signOut();
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.click('Sign in');
	await b.fill('Code from your app, or a recovery code', codes[0]!);
	await b.click('Continue');
	await b.at('/account');

	// Without a word: the passkey alone.
	await signOut();
	await b.click('Use a passkey');
	await b.at('/account');
	await b.sees('9 left');
	await b.picture('6-protected');
	expect(b.complaints).toEqual([]);
});

it('asks again before something that matters', async () => {
	const { email, password } = await newAccount({ name: 'Bob' }, site);
	await b.open('about:blank');
	await b.send('Network.clearBrowserCookies');
	await b.open(`${site}/signin?next=/account`);
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.click('Sign in');
	await b.click('Add a passkey');
	await b.click('I have them');
	// Protected now, but signed in with the password alone.
	await b.click('New codes');
	await b.sees('Confirm that it is you');
	await b.picture('7-confirm');
	await b.click('Use a passkey');
	await b.sees('Your recovery codes');
	await b.click('I have them');
	await b.click('More for the password');
	await b.click('Remove');
	await b.sees('If you lose that, coming back is harder');
	await b.picture('8-remove');
	await b.click('Cancel');
	expect(b.complaints).toEqual([]);
});

it('lets an administrator in with a link from the machine', async () => {
	const { email } = await newAccount({ name: 'Cleo' }, site);
	await idp('account give-admin', { email }, site);
	const link = (await idp('emergency sign-in', { email }, site)).match(/http\S+/)![0];
	await b.open('about:blank');
	await b.send('Network.clearBrowserCookies');
	await b.open(link);
	await b.sees('This link was made on the machine');
	await b.picture('9-emergency');
	await b.click('Sign in');
	await b.at('/account');
	await b.click('Add a passkey');
	await b.sees('Your recovery codes');
	expect(b.complaints).toEqual([]);
});
