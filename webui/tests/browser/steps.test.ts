// Opening an account, step by step, in the four looks (specs/010-looks).
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import { fromMail } from '../api/client.js';
import { newAdmin } from '../api/protected.js';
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

it('opens an account step by step in every look', async () => {
	const { browser: admin } = await newAdmin();
	const wrong: string[] = [];
	const step = async (what: string) => {
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${what}, ${width}`)));
			await whole(`looks-${what}-${width}`, width);
		}
	};
	const type = async (code: string) => {
		await b.click('Code from the mail', true);
		await b.send('Input.insertText', { text: code });
	};
	for (const { id } of looks) {
		const email = `ada.${id}.${randomUUID().slice(0, 8)}@example.test`;
		await admin.people.invite({ email });
		await b.open(site);
		await b.sees('Cannot sign in?');
		await wear(id, `${site}/join#${await fromMail(email)}`, 'You are invited to Second');
		await step(`join-1-${id}`);
		await b.click('Send me the code');
		await b.sees('We sent a code to');
		await step(`join-2-${id}`);
		await type('1234 5');
		await b.click('Continue');
		await b.sees('The code has eight digits');
		// The right one takes the place of the wrong one.
		await type(await fromMail(email, 2));
		await b.click('Continue');
		await b.fill('Your name', 'Ada Example');
		await b.fill('Password, at least 15 characters', 'short');
		await b.sees('5 of 15 characters');
		await step(`join-3-${id}`);
	}
	await b.fill('Password, at least 15 characters', 'horses eat 42 batteries');
	await b.sees('Long enough');
	await b.click('Open the account');
	await b.sees('How you sign in');
	expect(wrong).toEqual([]);
	expect(b.complaints).toEqual([]);
}, 120_000);
