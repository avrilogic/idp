// The way, the map and the four looks in a real browser (specs/010-looks).
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import { newAccount, signedIn } from '../api/client.js';
import { program } from '../api/program.js';
import { Chrome } from './chrome.js';
import { looker, readable } from './looker.js';

const site = inject('url');
let b: Chrome;
const { size, whole, wear, check } = looker(() => b);
beforeAll(async () => {
	b = await Chrome.start();
	await b.newDevice();
});
afterAll(() => b?.close());

const AGENTS = [
	'Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1',
	'Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36'
];

it('shows the way there and the map of where somebody is', async () => {
	const who = await newAccount({ name: 'Ada Example', ...readable('ada') });
	const names = ['KataLab', 'Field Notes', 'Game Night', 'Carpool', 'Reading Room'];
	const [lab, notes, games, car, books] = await Promise.all(names.map((name) => program({ name, everybody: true })));
	for (const [i, at] of [[lab, games], [games, car]].entries()) {
		const elsewhere = await signedIn(who, undefined, AGENTS[i]);
		for (const p of at) await p!.login(elsewhere);
	}

	// The way: who waits, before anybody has signed in.
	await size(1280);
	await b.open(`${lab!.address}/login`);
	await b.sees('Continue to KataLab');
	const door = await b.run<string>('location.href');
	const wrong: string[] = [];
	// On the pass, the name of the goal may need two lines; its sign stands below it.
	await size(360);
	await wear('pass', `${site}/signin`, 'Cannot sign in?');
	const [name, sign] = await b.run<number[]>(`[document.querySelector('.pass-big').getBoundingClientRect().bottom, document.querySelector('.goal :is(.tile, .person)').getBoundingClientRect().top]`);
	expect(name).toBeLessThanOrEqual(sign!);
	await whole('looks-signin-account-pass-360', 360);
	for (const { id } of looks) {
		await wear(id, door, 'Continue to KataLab');
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${id}, sign-in, ${width}`)));
			await whole(`looks-signin-${id}-${width}`, width);
		}
	}
	await size(1280);
	await wear('pass', door, 'Continue to KataLab');
	await b.fill('E-mail', who.email);
	await b.fill('Password', who.password);
	await b.click('Continue to KataLab');
	await b.sees('"claims"');
	for (const p of [notes, books]) {
		await b.open(`${p!.address}/login`);
		await b.sees('"claims"');
	}

	await b.open(`${site}/account`);
	await b.sees('Signed in on 3 browsers');
	await b.sees('Signed in to Field Notes');
	for (const { id } of looks) {
		await wear(id, `${site}/account`, 'Signed in to Field Notes');
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${id}, account, ${width}`)));
			await whole(`looks-account-${id}-${width}`, width);
		}
	}
	expect(wrong).toEqual([]);

	// One stop less.
	await size(1280);
	await wear('pass', `${site}/account`, 'Signed in to Field Notes');
	const stop = `[...document.querySelectorAll('.map .stop')].find((s) => s.ariaLabel.startsWith('Sign out of Field Notes'))`;
	await b.run(`${stop}.click()`);
	await b.sees('Sign out of Field Notes?');
	await b.click('Sign out');
	await b.until('the stop to go', () => b.run<boolean>(`!${stop}`));
	// The same as a list, which the address remembers.
	await b.click('Show as a list');
	await b.sees('This browser');
	expect(await b.run('location.search')).toBe('?show=list');

	// Another look at once, with its own colours, and after coming back.
	await b.click('Ring');
	await b.sees('One step is missing, Ada');
	const worn = () => b.run('[document.documentElement.dataset.look, document.documentElement.dataset.theme].join()');
	expect(await worn()).toBe('ring,violet');
	await b.click('Forest');
	await b.click('Lines');
	await b.open(`${site}/signin`);
	await b.sees('Cannot sign in?');
	expect(await worn()).toBe('lines,forest');
	expect(b.complaints).toEqual([]);
}, 120_000);
