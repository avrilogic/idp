// "Report a problem" from the user menu to the inbox (014, US1): what the page
// says goes along is what arrives.
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import type { Arrived } from '../api/inbox.js';
import { newPerson } from '../api/client.js';
import { Chrome } from './chrome.js';
import { looker } from './looker.js';

const site = inject('url');
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
});
afterAll(() => b.close());

it('reports a problem, and sends along what it says', async () => {
	const { email, password } = await newPerson();
	const { size, check } = looker(() => b);
	await size(1100, 1000);
	await b.open(`${site}/account?opened=a-link`);
	await b.fill('E-mail', email);
	await b.fill('Password', password);
	await b.click('Sign in');
	const report = async (title: string, along: boolean) => {
		await b.click('Account');
		await b.click('Report a problem');
		await b.click('Send');
		await b.sees('is missing');
		await b.click('Idea');
		await b.fill('In one line', title);
		await b.fill('Description', 'So that one finds things again.');
		if (!along) await b.click('Send this along', true);
		await b.picture(`report-${along ? 'all' : 'less'}`);
		expect(await check('the dialog', '[data-testid=report]')).toEqual([]);
		await b.click('Send');
		await b.sees('Your report has the number #');
		await b.click('Close');
		const all = (await (await fetch(inject('inbox'))).json()) as Arrived[];
		return all.find((r) => r.title === title)!;
	};
	const agent = await b.run<string>('navigator.userAgent');
	const name = `A search ${crypto.randomUUID()}`;
	expect(await report(name, true)).toMatchObject({ kind: 'KIND_IDEA', text: 'So that one finds things again.', page: '/account', browser: agent });
	expect(await report(`${name} again`, false)).toMatchObject({ page: '', browser: '' });
	expect(b.complaints).toEqual([]);
});
