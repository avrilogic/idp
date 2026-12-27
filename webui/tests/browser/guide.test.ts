// The pictures of the README and the user guide (docu/images), of an invented
// house. Only by hand, and alone:
//
//   IDP_PICTURES=<folder> IDP_PICTURE_SCALE=2 npm run test:browser -- guide
import { afterAll, expect, inject, it } from 'vitest';
import type { Chrome } from './chrome.js';
import { adminIn, furnish, names } from './house.js';
import { looker } from './looker.js';

const site = inject('houseUrl');
let b: Chrome | undefined;
afterAll(() => b?.close());

it.runIf(process.env.IDP_PICTURE_SCALE)('photographs every page of the guide', async () => {
	const { bob, groups, rule } = await furnish(site);
	b = await adminIn(site, names('').at('ada'), 'Ada Example');
	const { size, whole, wear } = looker(() => b!);
	const admin = `${site}/admin`;
	const notes = `${admin}/programs/field-notes`;
	const pages = [
		['overview', admin, 'What happened last'],
		['people', `${admin}/people`, 'Open invitations'],
		['person', `${admin}/people/${bob}`, 'How they sign in'],
		['groups', `${admin}/groups`, 'Reading circle'],
		['programs', `${admin}/programs`, 'KataLab'],
		['roles', notes, 'What the roles contain'],
		['give', `${notes}/give?to=group:${groups['Reading circle']}&role=admin`, 'Somebody gets more to manage'],
		['manifest', `${notes}/manifest`, 'can now'],
		['why', `${admin}/why?person=${bob}&program=field-notes&action=page.edit`, 'A role contains it'],
		['rules', `${admin}/rules`, 'Exports stay in the house'],
		['rule', `${admin}/rules/rule?rule=${rule}`, 'Nobody can do more or less by this.'],
		['settings', `${admin}/settings`, 'This service'],
		['health', `${admin}/health`, 'Failed sign-ins'],
		['account', `${site}/account`, 'Where you are signed in']
	] as const;
	for (const mode of ['light', 'dark']) {
		for (const [name, address, until] of pages) {
			for (const width of name === 'overview' || name === 'account' ? [1280, 390] : [1280]) {
				await size(width);
				await wear('pass', address, until, mode);
				await whole(`${name}-${mode}-${width}`, width);
			}
		}
	}
	expect(b.complaints).toEqual([]);
}, 180_000);
