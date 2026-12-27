// A program connects itself with one line (specs/012-pairing, US1 and US4).
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { connect } from '../api/program.js';
import { idp, newAccount, signedIn } from '../api/client.js';
import { Chrome } from './chrome.js';
import { looker } from './looker.js';

const site = inject('otherUrl');
let b: Chrome;
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

it('makes a line, waits for the program and says who may use it', async () => {
	const { size, whole, check } = looker(() => b);
	const wrong: string[] = [];
	const look = async (name: string) => {
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${name}, ${width}`)));
			await whole(`pairing-${name}-${width}`, width);
		}
		await size(1280);
	};
	const line = () => b.until('the line', () => b.run<string | null>(`document.querySelector('dd.font-mono')?.textContent ?? null`));

	const ada = await newAccount({ name: 'Ada Example' }, site);
	await idp('account give-admin', { email: ada.email }, site);
	const bob = await newAccount({ name: 'Bob Example' }, site);
	await signedIn(bob, site);
	await size(1280);
	await b.open(`${site}/account`);
	await b.fill('E-mail', ada.email);
	await b.fill('Password', ada.password);
	await b.click('Sign in');
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.open(`${site}/admin/programs`);
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');

	await b.click('Add a program');
	await b.sees('How long the line works');
	await b.fill('Name', 'Field Notes');
	await b.fill('Where it runs', 'http://notes.example.org');
	await b.click('Make the line');
	await b.sees('Write the address of the program');
	await b.fill('Where it runs', 'https://notes.example.org');
	await look('1-new');
	await b.click('Make the line');
	await b.sees('Make a line that connects Field Notes');
	await b.click('Confirm with a passkey');
	await b.sees('Waiting for the program');
	const first = await line();
	expect(first).toMatch(/\/#key=idpp_/);
	await look('2-waiting');

	// Somebody uses it at another address first: the page says so.
	const at = (host: string) => ({ redirect_uris: [`https://${host}/auth/idp/callback`], idp_accounts: ['link', 'keep'] });
	expect((await connect(first, at('evil.example.org'))).status).toBe(403);
	await b.sees('it is not at notes.example.org');
	await look('3-refused');

	const joined = await connect(first, at('notes.example.org'));
	expect(joined.status).toBe(201);
	const id = joined.body.client_id!;
	// The page goes on by itself.
	await b.at(`/admin/programs/${id}`);
	await b.sees('It connected itself');
	await b.sees('Not proved yet');
	await b.sees('Nobody may use it now.');
	await look('4-connected');

	await b.click('Connect anew');
	await b.sees('does not count any more');
	await b.click('Make the line');
	await b.click('Confirm with a passkey');
	await b.sees('Waiting for the program');
	const second = await line();
	await look('5-anew');
	const again = await connect(second, at('notes.example.org'));
	expect(again.body.client_id).toBe(id);
	await b.sees('Field Notes is connected anew');

	// One that is left open stands in the list.
	await b.open(`${site}/admin/programs/new`);
	await b.sees('How long the line works');
	await b.click('Make the line');
	await b.click('Confirm with a passkey');
	await b.sees('Waiting for the program');
	const third = await line();
	await b.open(`${site}/admin/programs`);
	await b.sees('Open lines');
	await look('6-programs');
	await b.click('Withdraw');
	await b.sees('The line does not work any more');
	expect((await connect(third)).status).toBe(401);

	await b.open(`${site}/admin/log`);
	await b.sees('was refused with a line that connects a program');
	await b.sees('used a line to add the program Field Notes');

	// A program asks with the line that every program may have, and shows a code.
	await b.open(`${site}/admin/programs/new`);
	await b.sees('Or it asks');
	const open = `${site}/#`;
	const asks = await connect(open, { ...at('wiki.example.org'), client_name: 'Wiki' });
	expect(asks.status).toBe(202);
	await b.open(`${site}/admin`);
	await b.sees('“Wiki” asks to be connected');
	await b.open(`${site}/admin/programs`);
	await b.sees('They ask to be connected');
	await look('7-asks');
	await b.click('Type its code');
	await b.sees('Its code');
	await b.fill('Code', 'BCDF GHJK');
	await b.click('Go on');
	await b.sees('No program waits with this code');
	await look('8-no-such-code');
	await b.fill('Code', asks.body.code!.toLowerCase());
	await b.click('Go on');
	await b.sees('wiki.example.org');
	await look('9-who-asks');
	await b.click('Connect');
	await b.sees('Connect Wiki at wiki.example.org');
	await b.click('Confirm with a passkey');
	await b.sees('Nobody may use it now.');
	const wiki = (await connect(open, at('wiki.example.org'), asks.keys)).body.client_id!;
	await b.at(`/admin/programs/${wiki}`);

	// Installed again: the link of the program leads to it, and there is one there already.
	const later = await connect(open, { ...at('wiki.example.org'), client_name: 'Wiki' });
	await b.open(later.body.link!);
	await b.sees('Connect Wiki anew');
	// To be compared with what the program shows.
	await b.sees(later.body.code!);
	await look('10-there-already');
	await b.click('Refuse');
	await b.sees('Refused. The program hears it');
	expect((await connect(open, { ...at('wiki.example.org'), client_name: 'Wiki' }, later.keys)).status).toBe(403);
	await b.open(`${site}/admin/log`);
	await b.sees('said yes to the program Wiki');
	expect(wrong).toEqual([]);
	expect(b.complaints).toEqual([]);
}, 150_000);
