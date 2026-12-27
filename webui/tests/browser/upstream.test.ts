// Signing in with another service in a real browser: there, back, and on.
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { idp, newAccount } from '../api/client.js';
import { CLIENT } from '../api/issuer.js';
import { Chrome } from './chrome.js';

const site = inject('otherUrl');
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

async function signIn(who: { email: string; password: string }) {
	await b.open(`${site}/signin`);
	await b.fill('E-mail', who.email);
	await b.fill('Password', who.password);
	await b.click('Sign in');
	await b.sees('How you sign in');
}
async function signOut() {
	await b.click('Account');
	await b.click('Sign out');
	await b.at('/signin');
}

it('sets a service up, links an account there and signs in with it', async () => {
	const admin = await newAccount({ name: 'Ada' }, site);
	await idp('account give-admin', { email: admin.email }, site);
	await signIn(admin);
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.open(`${site}/admin/settings`);
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');
	await b.sees('Sign in with Test');
	await b.fill('Client ID', CLIENT.clientId);
	await b.fill('Client secret', CLIENT.clientSecret);
	await b.picture('upstream-1-settings');
	// As browser extensions do it: an icon beside the field, absolute. The page must not get wider.
	const wider = `(() => { const root = document.documentElement, before = root.scrollWidth;
		const icon = document.querySelector('[name=upstream-client]').parentElement.appendChild(document.createElement('i'));
		icon.style.position = 'absolute'; const by = root.scrollWidth - before; icon.remove(); return by; })()`;
	expect(await b.run(wider)).toBe(0);
	await b.run(`document.querySelector('[name=upstream-client]').closest('form').requestSubmit()`);
	await b.sees('Let people sign in with Test');
	await b.click('Confirm with a passkey');
	await b.sees('Settings saved');
	await b.sees('0 people are linked');

	await b.open(`${site}/account`);
	await b.click('Link Test');
	await b.click('Go on as ada');
	await b.sees('ada@elsewhere.test');
	await b.at('/account');
	await b.picture('upstream-2-linked');
	await signOut();

	await b.sees('Cannot sign in?');
	await b.picture('upstream-3-signin');
	await b.click('Continue with Test');
	await b.click('Stop');
	await b.sees('You stopped there');
	await b.picture('upstream-4-stopped');
	await b.click('To the sign-in page');
	await b.click('Continue with Test');
	await b.click('Go on as ada');
	await b.sees('One more step');
	await b.picture('upstream-5-more');
	await b.click('Use a passkey');
	await b.sees('How you sign in');
	await signOut();

	await b.click('Continue with Test');
	await b.click('Go on as bob');
	await b.sees('You are new here');
	await b.picture('upstream-6-new');

	// Whoever is signed in proves it again in a window of its own.
	const person = await newAccount({ name: 'Bob' }, site);
	await signIn(person);
	await b.click('Link Test');
	await b.click('Go on as bob');
	await b.sees('bob@elsewhere.test');
	await b.click('Remove the link to Test');
	await b.sees('Remove the link to Test?');
	await b.run(`{
		const real = window.fetch;
		window.fetch = (what, how) => {
			if (!String(what.url ?? what).includes('RemoveLink')) return real(what, how);
			window.fetch = real;
			const headers = { 'Content-Type': 'application/json', 'idp-confirm': 'yes' };
			return Promise.resolve(new Response('{"code":"permission_denied","message":"confirm"}', { status: 403, headers }));
		};
	}`);
	await b.click('Remove');
	await b.sees('Confirm that it is you');
	await b.picture('upstream-7-confirm');
	await b.click('Continue with Test');
	await b.inWindow(() => b.click('Go on as bob'));
	await b.sees('Link removed');
	expect(b.complaints).toEqual([]);
});
