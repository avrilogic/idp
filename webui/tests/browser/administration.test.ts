// The administration in every look (specs/011-administration): what stands on
// its pages is legible, the map changes who may use a program, and roles are
// given and taken where one reads what that does (specs/004-permissions).
import { randomUUID } from 'node:crypto';
import { afterAll, beforeAll, expect, inject, it } from 'vitest';
import { looks } from '../../src/lib/look/looks.js';
import type { Chrome } from './chrome.js';
import { adminIn, furnish, names } from './house.js';
import { looker } from './looker.js';

const site = inject('houseUrl');
const some = randomUUID().slice(0, 6);
const { at } = names(some);
let bob = '';
let groups: Record<string, string> = {};
let rule = '';
let digest = '';

beforeAll(async () => {
	({ bob, groups, rule, digest } = await furnish(site, some));
}, 60_000);

/** A browser of its own for each look, all at the same time. */
const browsers: Chrome[] = [];
afterAll(() => Promise.all(browsers.map((b) => b.close())));
async function admin(name: string) {
	const b = await adminIn(site, at(name.split(' ')[0]!.toLowerCase()), name);
	browsers.push(b);
	return b;
}

const NAMES = { pass: 'Ada Example', ring: 'Ines Ejemplo', words: 'Omar Exempel', lines: 'Lea Voorbeeld' };
it.concurrent.each(looks)('$name: every page is legible, wide and narrow', async ({ id }) => {
	const b = await admin(NAMES[id]);
	const { size, whole, wear, check } = looker(() => b);
	const pages = [
		['overview', '', 'What happened last'],
		['people', '/people', 'Open invitations'],
		['person', `/people/${bob}`, 'How they sign in'],
		['groups', '/groups', 'Reading circle'],
		['programs', '/programs', 'KataLab'],
		['program', `/programs/katalab-${some}`, 'Enter this in the program'],
		['roles', `/programs/field-notes-${some}`, 'What the roles contain'],
		['give', `/programs/field-notes-${some}/give?to=group:${groups['Reading circle']}&role=admin`, 'Somebody gets more to manage'],
		['give-program', `/programs/field-notes-${some}/give?to=program:${digest}&role=editor`, 'Digest can now'],
		['itself', `/programs/${digest}`, 'What it may do elsewhere'],
		['role', `/programs/field-notes-${some}/role`, 'Save the role'],
		['manifest', `/programs/field-notes-${some}/manifest`, 'can now'],
		['why', `/why?person=${bob}&program=field-notes-${some}&action=page.edit&key=true`, 'A role contains it'],
		['why-program', `/why?asking=${digest}&program=field-notes-${some}&action=people.manage`, 'A program can never do this.'],
		['rules', '/rules', 'Exports stay in the house'],
		['rule', `/rules/rule?rule=${rule}`, 'Nobody can do more or less by this.'],
		['group', `/groups/${groups['Family']}`, 'What it gives'],
		['new', '/programs/new', 'How long the line works'],
		['by-hand', '/programs/new?how=hand', 'What it is'],
		// With all entries, measuring them takes longer than all other pages.
		['log', '/log?about=group.', 'added a group'],
		['settings', '/settings', 'This service'],
		['health', '/health', 'Failed sign-ins']
	] as const;
	const wrong: string[] = [];
	for (const [name, path, until] of pages) {
		await size(1280);
		await wear(id, `${site}/admin${path}`, until);
		for (const width of [1280, 360]) {
			await size(width);
			wrong.push(...(await check(`${id}, ${name}, ${width}`)));
			await whole(`admin-${name}-${id}-${width}`, width);
		}
	}
	expect(wrong).toEqual([]);
	expect(b.complaints).toEqual([]);
}, 240_000);

it('lets a group in and keeps it out on the map', async () => {
	const b = await admin('Uma Primer');
	const { size, wear, check } = looker(() => b);
	await size(1280);
	await wear('pass', `${site}/admin`, 'Who may use what');
	const group = `Family ${some}`;
	await b.click(`${group} may not use Print Shop: let in`);
	await b.sees(`Let “${group}” into Print Shop?`);
	await b.click('Let in');
	await b.sees(`${group} may use Print Shop`);
	// Once it has come up, it stays under the pointer.
	await b.run('new Promise((done) => setTimeout(done, 600))');
	const [x, y] = await b.run<number[]>(`{ const r = document.querySelector('[data-sonner-toast]').getBoundingClientRect(); [r.x + r.width / 2, r.y + r.height / 2] }`);
	await b.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
	const wrong: string[] = [];
	for (const { id } of looks) {
		for (const type of ['error', 'success']) {
			await b.run(`document.documentElement.dataset.look = '${id}'; document.querySelector('[data-sonner-toast]').dataset.type = '${type}'`);
			wrong.push(...(await check(`toast, ${id}, ${type}`, '[data-sonner-toaster]')));
			await b.picture(`admin-toast-${type}-${id}`);
		}
	}
	expect(wrong).toEqual([]);
	await b.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 5, y: 5 });
	await b.click(`${group} may use Print Shop: keep out`);
	await b.sees('Whoever has no other way in is signed out there at once.');
	await b.click('Keep out');
	await b.sees(`${group} may not use Print Shop any more`);
	expect(b.complaints).toEqual([]);
});

it('gives a role and takes it, says why not, and accepts more', async () => {
	const b = await admin('Vera Modell');
	const { size } = looker(() => b);
	await size(1280);
	const circle = `Reading circle ${some}`;
	// From the map: the free place knows who, and where.
	await b.click(`Workshop ${some} may not use Field Notes: give a role`);
	await b.at(`/admin/programs/field-notes-${some}/give`);
	await b.sees(`Workshop ${some}`);
	await b.click(`Choose somebody else than Workshop ${some}`);
	await b.fill('Who', 'Reading');
	await b.until('the group', () => b.run<boolean>(`{ const e = [...document.querySelectorAll('[aria-label="To choose from"] button')].find((e) => e.textContent.includes('${circle}')); e?.click(); !!e }`));
	await b.run(`document.querySelector('[role=radio][data-value=admin]').click()`);
	// Bob is Administrator himself for two days; Dan becomes one by it (US1.4, US6.1).
	await b.sees('Bob Muster can do this for longer');
	await b.sees('Bob Muster can do this anyway (Administrator, given to them, until ');
	await b.sees('Dan Sample can now');
	await b.fill('Why', 'runs the club');
	await b.picture('roles-1-give');
	await b.click('Give the role');
	await b.sees('Give the role “Administrator” in Field Notes');
	await b.click('Confirm with a passkey');
	await b.at(`/admin/programs/field-notes-${some}`);
	await b.sees('“runs the club”');
	await b.picture('roles-2-program');

	// Taking away says who keeps what (US1.5), and needs no touch.
	await b.click(`Take “Administrator” from ${circle}`);
	await b.sees('Dan Sample can no longer');
	await b.picture('roles-3-take');
	await b.click('Take away');
	await b.sees(`${circle} no longer has “Administrator”`);

	await b.open(`${site}/admin/why?person=${bob}&program=field-notes-${some}&action=people.manage&key=true`);
	await b.sees('Keys and agents can never do this.');
	await b.click('With a key of theirs, or by an agent', true);
	await b.sees('Yes.');

	// Its next version (US4.2): who gets more stands there before.
	await b.open(`${site}/admin/programs/field-notes-${some}`);
	await b.click('Look at it');
	await b.sees('Delete notebooks');
	await b.sees('Gone from it');
	await b.click('Accept');
	await b.sees('Version 13 counts now');

	// A role of our own has not grown (US7.2).
	await b.sees('version 13 of its list');
	await b.click('Night shift');
	await b.sees('One action has come since you chose these.');
	await b.click('Remove');
	await b.sees('Nobody can do more or less by this.');
	await b.click('Cancel');
	await b.click('Change');
	await b.sees('New since you chose.');
	await b.click('Save the role');
	await b.sees('The role “Night shift” is saved');

	// Putting somebody into a group that has a role (US6.1).
	await b.open(`${site}/admin/people/${bob}`);
	await b.sees('What they may do');
	await b.sees('Administrator, given to them');
	await b.click(`Family ${some}`, true);
	await b.sees('Bob Muster can do this for a shorter time');
	expect(b.complaints).toEqual([]);
}, 60_000);

it('gives a role to a program, and says what that opens (specs/016)', async () => {
	const b = await admin('Nora Voorbeeld');
	const { size } = looker(() => b);
	await size(1280);
	const notes = `/admin/programs/field-notes-${some}`;
	await b.open(site + notes);
	await b.sees('last used: Today');
	await b.click('Take “Reader” from Digest');
	await b.sees('Digest can no longer');
	await b.click('Take away');
	await b.sees('Digest no longer has “Reader”');

	await b.open(`${site}/admin/why?asking=${digest}&program=field-notes-${some}&action=notebook.read`);
	await b.sees('Digest may not use Field Notes');
	await b.sees('Until lately it had Reader, given to it');
	await b.click('Give “Reader”');
	await b.at(`${notes}/give`);
	await b.sees('may see there what it reads here');
	await b.click('Choose somebody else than Digest');
	await b.fill('Who', 'car');
	await b.sees('Connects with a password.');
	await b.fill('Who', 'dig');
	await b.until('the program', () => b.run<boolean>(`{ const e = [...document.querySelectorAll('[aria-label="To choose from"] button:not(:disabled)')].find((e) => e.textContent.includes('Digest')); e?.click(); !!e }`));
	await b.sees('Digest can now');
	await b.picture('programs-1-give');
	await b.click('Give the role');
	await b.at(notes);
	await b.sees('for itself · by Nora Voorbeeld');
	await b.sees('not used yet');
	await b.picture('programs-2-roles');

	// Whoever connects it anew hands all this on (US3.2).
	await b.open(`${site}/admin/programs/${digest}`);
	await b.sees('What it may do elsewhere');
	await b.click('Connect anew');
	await b.sees('Digest is Reader in Field Notes.');
	await b.picture('programs-3-anew');
	expect(b.complaints).toEqual([]);
}, 60_000);

it('makes a rule, says what it takes, and why somebody cannot', async () => {
	const b = await admin('Wim Esimerkki');
	const { size } = looker(() => b);
	await size(1280);
	await b.open(`${site}/admin/rules`);
	await b.click('New network');
	await b.fill('Name', 'Home');
	await b.fill('Addresses, one or a range in each line', '198.51.100.0/24');
	await b.click('Save');
	await b.sees('Network saved');

	// The first rule, as the empty page suggests it (US8.1).
	await b.click('New rule');
	await b.at('/admin/rules/rule');
	await b.sees('Nobody can manage anything in any program, ever.');
	await b.sees('Nobody can manage anything there any more');
	await b.click('They are', true);
	await b.choose('Signed in with a passkey');
	const press = (label: string) => b.until(label, () => b.run<boolean>(`{ const e = [...document.querySelectorAll('label')].find((e) => e.textContent.trim().startsWith('${label}')); e?.control.click(); !!e }`));
	await press('Home');
	await b.sees('Nobody can manage anything in any program, unless from Home, or signed in with a passkey.');
	await b.sees('Bob Muster can do this in fewer cases');
	await b.sees('no network counts yet');
	await b.picture('rules-1-new');
	await b.fill('Name', 'Managing from home');
	await b.click('Save the rule');
	await b.at('/admin/rules');
	await b.sees('The rule “Managing from home” holds');
	await b.picture('rules-2-list');

	// Why not (US8.4)? No network counts there yet.
	const why = `${site}/admin/why?person=${bob}&program=field-notes-${some}&action=people.manage`;
	await b.open(why);
	await b.sees('The rule “Managing from home”');
	await b.sees('It would work signed in with a passkey.');
	await b.open(`${site}/admin/programs/field-notes-${some}`);
	await press('It knows where people are');
	await b.sees('also behind a proxy');
	await b.sees('Bob Muster can do this in more cases');
	await b.picture('rules-3-where');
	await b.click('Yes, it does');
	await b.click('Confirm with a passkey');
	await b.sees('Networks count in Field Notes');
	await b.open(why);
	await b.sees('It would work from Home, or signed in with a passkey.');
	await b.picture('rules-4-why');
	await b.open(`${site}/admin/people/${bob}`);
	await b.sees('Not always: Manage people.');

	await b.open(`${site}/admin/rules`);
	await b.click('Remove “Managing from home”');
	await b.sees('What it forbids is open again at once.');
	await b.click('Remove');
	await b.click('Confirm with a passkey');
	await b.sees('The rule “Managing from home” is gone');
	expect(b.complaints).toEqual([]);
}, 60_000);
