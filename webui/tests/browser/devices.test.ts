// The programs below a browser on the page Account.
import { afterAll, beforeAll, expect, inject, it, vi } from 'vitest';
import { newAccount } from '../api/client.js';
import { program } from '../api/program.js';
import { Chrome } from './chrome.js';

const site = inject('url');
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

it('shows where somebody is signed in and signs them out there', async () => {
	const who = await newAccount();
	const wiki = await program({ name: 'Wiki', everybody: true }, { outs: [] });
	const cloud = await program({ name: 'Cloud', everybody: true });
	await b.open(`${wiki.address}/login`);
	await b.fill('E-mail', who.email);
	await b.fill('Password', who.password);
	await b.click('Continue to Wiki');
	await b.sees('"claims"');
	await b.open(`${cloud.address}/login`);
	await b.sees('"claims"');

	await b.open(`${site}/account#browsers`);
	await b.sees('Wiki');
	await b.sees('Cloud');
	await b.picture('devices-1');
	const stop = `document.querySelector('[aria-label^="Sign out of Wiki"]')`;
	await b.run(`${stop}.click()`);
	await b.sees('Sign out of Wiki?');
	await b.click('Sign out');
	await b.until('the program to go', () => b.run<boolean>(`!${stop}`));
	await b.sees('Cloud');
	await vi.waitFor(() => expect(wiki.heard).toHaveLength(1));
});
