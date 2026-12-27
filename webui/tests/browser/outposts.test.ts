// Outposts in the administration (specs/005-outposts): one joins with its line,
// guards a host, and gives it back.
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import { idp, newAccount } from '../api/client.js';
import { outpost } from '../api/outpost.js';
import { Chrome } from './chrome.js';
import { looker } from './looker.js';

const site = inject('otherUrl');
const some = crypto.randomUUID().slice(0, 8);
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

it('adds an outpost, lets it guard a host and removes both', async () => {
	const { size, whole, wear, check } = looker(() => b);
	const wrong: string[] = [];
	const look = async (name: string, within?: string) => {
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${name}, ${width}`, within)));
			await whole(`outposts-${name}-${width}`, width);
		}
		await size(1280);
	};
	const confirmed = async (what: string) => {
		await b.sees(what);
		await b.click('Confirm with a passkey');
	};

	const ada = await newAccount({ name: 'Ada Example' }, site);
	await idp('account give-admin', { email: ada.email }, site);
	await size(1280);
	await b.open(`${site}/account`);
	await b.fill('E-mail', ada.email);
	await b.fill('Password', ada.password);
	await b.click('Sign in');
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.open(`${site}/admin/outposts`);
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');

	await b.click('Add an outpost');
	await b.sees('What it is called');
	await b.fill('Name', 'Home');
	await b.click('Make its line');
	await confirmed('Add the outpost Home');
	await b.sees('Waiting for the outpost');
	await look('line');
	const line = await b.run<string>(`document.querySelector('dd.font-mono').textContent`);
	expect(line).toMatch(/\/#key=idpp_/);
	await outpost(line);
	// The page goes on by itself.
	await b.sees('It has joined. Now say what it guards.');
	await b.sees('With a key that it made itself');
	const id = await b.run<string>('location.pathname.split("/").at(-1)');

	await b.click('Guard a host');
	await b.fill('Name', 'Wiki');
	await b.fill('Address', 'http://wiki.example.org');
	await b.fill('Open to everybody', '/*');
	await b.click('Guard it');
	await b.sees('Write the address of the app');
	await b.sees('Write one path in each line');
	await look('host', '[role=dialog]');
	const host = `wiki-${some}.example.org`;
	await b.fill('Address', `https://${host}`);
	await b.fill('Open to everybody', '/health');
	await b.click('Guard it');
	await confirmed(`Let Home guard https://${host}`);
	await b.sees('Open to everybody: /health');
	await b.sees('Nobody may use it yet');

	await b.click('Change how Wiki is guarded');
	await b.click('Headers that the app reads').catch(() => b.run(`document.querySelector('[role=dialog] summary').click()`));
	await b.fill('User name', 'Remote-User');
	await b.click('Save');
	await confirmed('Change how Wiki is guarded');
	await b.sees('Also tells the app in Remote-User');

	// Its program says so, and offers no line and no key.
	await b.click('Wiki');
	await b.at(`/admin/programs/${host}`);
	await b.sees('An outpost guards it');
	expect(await b.text()).not.toMatch(/Let it connect itself|New key|Enter this in the program/);
	await look('program');

	for (const { id: worn } of looks) {
		for (const [name, path, until] of [
			['list', '', '1 outpost'],
			['one', `/${id}`, 'How it is connected'],
			['new', '/new', 'What it is called']
		] as const) {
			await wear(worn, `${site}/admin/outposts${path}`, until);
			await look(`${name}-${worn}`);
		}
	}
	expect(wrong).toEqual([]);

	await wear('pass', `${site}/admin/outposts/${id}`, 'How it is connected');
	await b.click('Stop guarding Wiki');
	await b.click('Stop guarding it');
	await b.sees('It can guard something once').catch(() => b.sees('None yet.'));
	await b.click('Remove this outpost');
	await b.click('Remove');
	await b.at('/admin/outposts');
	expect(b.complaints).toEqual([]);
}, 240_000);
