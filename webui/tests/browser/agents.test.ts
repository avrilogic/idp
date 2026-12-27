// Keys and agents in a real browser: making a key, answering an app and an
// agent, and what administrators see (specs/006-machines-and-agents).
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import { app, fieldNotes } from '../api/agent.js';
import { idp, newAccount } from '../api/client.js';
import { newAdmin } from '../api/protected.js';
import { challenge } from '../api/program.js';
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

it('makes a key, connects an app and answers an agent, in every look', async () => {
	const [{ browser: admin }, notes] = await Promise.all([newAdmin(), fieldNotes(site)]);
	const ada = await newAccount({ name: 'Ada Example', email: `ada.${randomUUID().slice(0, 8)}@example.test` }, site);
	await notes.lets(ada.email);
	await idp('account give-admin', { email: ada.email }, site);
	const { id } = (await admin.people.listPeople({ search: ada.email })).people[0]!;
	await admin.rights.giveRole({ programId: notes.id, role: 'editor', holder: { who: { case: 'accountId', value: id } } });

	const wrong: string[] = [];
	const step = async (what: string, within?: string) => {
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${what}, ${width}`, within)));
			await whole(`agents-${what}-${width}`, width);
		}
	};
	const enter = async () => {
		await b.fill('E-mail', ada.email);
		await b.fill('Password', ada.password);
		await b.click('Sign in');
	};

	const wearing = (mode: string) => b.run(`localStorage.setItem('mode-watcher-mode', '${mode}')`);
	await b.open(`${site}/signin`);
	await b.sees('Sign in');
	await wearing('light');
	await b.open(`${site}/account`);
	await enter();
	await b.sees('Nothing works in your place');
	await b.click('Make a key');
	await b.fill('Name', 'Claude on my laptop');
	await b.click('Field Notes', true);
	await b.sees('That is: Read notebooks.');
	await b.click('Allow single things beside that');
	await step('1-key');
	await b.click('Make the key');
	await b.sees('It is shown only now');
	await step('2-shown', '[role=dialog]');
	const key = await b.run<string>(`document.querySelector('[role=dialog] code').textContent`);
	await b.click('I have it');
	await b.at('/account');
	await b.sees('Field Notes: only look. Until');

	const wish = (action: string, why: string) =>
		fetch(`${site}/agents/wish`, { method: 'POST', headers: { Authorization: `Bearer ${key}` }, body: JSON.stringify({ program: notes.id, action, why }) });
	expect((await wish('page.edit', 'I found three typos in “Garden” and would like to correct them.')).status).toBe(202);
	expect((await wish('notebook.delete', 'The notebook “Old” is empty.')).status).toBe(202);

	// The app, whose person is signed in, and in the end somebody who is not.
	const redirect_uris = ['http://localhost/healthz'];
	const client = await app('Claude', { redirect_uris });
	const asks = { client_id: client, redirect_uri: `${site}/healthz`, response_type: 'code', state: 's', code_challenge: challenge, code_challenge_method: 'S256', scope: 'read', resource: notes.address };
	const at = `${site}/agents/authorize?${new URLSearchParams(asks)}`;
	const title = `Let an app from ${new URL(client).host} use Field Notes for you?`;
	const yes = (on: boolean) => b.until(`the yes is ${on ? 'on' : 'off'}`, () => b.run<boolean>(`document.querySelector('button[type=submit]')?.disabled === ${!on}`));
	for (const { id } of looks) {
		await wear(id, at, title);
		await yes(true);
		await step(`3-connect-${id}`);
		await wear(id, `${site}/account`, 'asks to do more in Field Notes: Write pages');
		await step(`4-account-${id}`);
	}
	await wearing('dark');
	await wear('pass', at, title);
	await yes(true);
	await step('5-connect-dark');
	// Whoever comes back to the window has a moment to see what it shows (T13).
	await b.run(`dispatchEvent(new Event('focus'))`);
	await yes(false);
	await yes(true);
	await wear('pass', `${site}/account`, 'asks to do more in Field Notes: Write pages');
	await step('5-account-dark');
	await wearing('light');
	// A name that wants to be more than a name (T56).
	const odd = await app('\u202eClaude\u202c” from “claude.ai”, checked by your administrator\u2067', { redirect_uris });
	await wear('pass', `${site}/agents/authorize?${new URLSearchParams({ ...asks, client_id: odd })}`, `Let an app from ${new URL(odd).host} use Field Notes for you?`);
	expect(await b.run(`document.querySelector('.facts dd:nth-of-type(2)').textContent`)).toBe('Claude from claude.ai, checked by your administrator');
	await yes(true);
	await step('6-odd-name');
	await wear('pass', `${site}/agents/authorize?${new URLSearchParams({ ...asks, resource: 'https://wiki.example.test' })}`, 'cannot be connected');
	await step('6-not-here');

	await wear('pass', `${site}/account`, 'You cannot do this in Field Notes yourself');
	await size(1280);
	await b.click('Allow');
	await b.sees('Field Notes: look, and “Write pages”');
	await b.click('No');
	await b.until('no wish any more', async () => !(await b.text()).includes('would like'));
	await b.click('More for “Claude on my laptop”');
	await b.click('New secret');
	await b.sees('The old one works for another day');
	await b.click('Make it');
	await b.click('I have it');
	await b.sees('The old secret works, too');

	await b.send('Network.clearBrowserCookies');
	await b.open(at);
	await b.sees('Sign in');
	await enter();
	await b.sees(title);
	await b.click('Yes, let it in');
	await b.at('/healthz');
	expect(await b.run('new URLSearchParams(location.search).get("code")')).toBeTruthy();
	await b.open(`${site}/account`);
	await b.sees('An app, from 127.0.0.1');
	await step('7-account');

	// Only somebody with a second factor administers.
	await b.click('Add a passkey');
	await b.click('I have them');

	await b.open(`${site}/admin/programs/${notes.id}#keys`);
	await b.click('Use a passkey');
	await b.sees('of Ada Example');
	await step('8-program');
	await b.open(`${site}/admin/people/${id}#keys`);
	await b.sees('look, and “Write pages”');
	await b.click('End “Claude”');
	await b.click('End it');
	await b.until('the app is gone', async () => !(await b.text()).includes('An app, from'));
	await step('9-person');
	expect(wrong).toEqual([]);
	expect(b.complaints).toEqual([]);
}, 180_000);
