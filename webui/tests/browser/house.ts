// A small house for the tests of the administration and for the pictures of the
// guide: people, groups and programs that nobody knows.
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { expect } from 'vitest';
import { Rule_Who } from '../../src/lib/gen/idp/v1/rights_pb.js';
import { idp, newAccount, signedIn } from '../api/client.js';
import { connect } from '../api/program.js';
import { newAdmin } from '../api/protected.js';
import { Chrome } from './chrome.js';

/** What an invented program says that can be done in it; the next version gives editors more. */
const list = (version: number) => ({
	manifest: 1,
	software: 'field_notes',
	version,
	title: 'Field Notes',
	actions: {
		'notebook.read': { title: 'Read notebooks', level: 'read' },
		'notebook.export': { title: 'Export everything', level: 'read', help: 'All pages of all notebooks, as one file', proof: 'again' },
		'page.edit': { title: 'Write pages', level: 'change' },
		...(version > 12 ? { 'notebook.delete': { title: 'Delete notebooks', level: 'change' } } : { 'page.print': { title: 'Print a page', level: 'read' } }),
		'people.manage': { title: 'Manage people', level: 'manage', person_only: true }
	},
	roles: {
		reader: { title: 'Reader', actions: ['notebook.read'], everyone: true },
		editor: { title: 'Editor', help: 'Writes pages', includes: ['reader'], actions: ['page.edit', ...(version > 12 ? ['notebook.delete'] : [])] },
		admin: { title: 'Administrator', help: 'Also manages people, and exports everything', includes: ['editor'], actions: ['notebook.export', 'people.manage'] }
	}
});

/** What things are called there: with a mark, several houses can stand at one place. */
export const names = (mark: string) => ({
	at: (name: string) => `${name}${mark && `-${mark}`}@example.test`,
	called: (name: string) => name + (mark && ` ${mark}`),
	under: (name: string) => name.toLowerCase().replace(' ', '-') + (mark && `-${mark}`)
});

export async function furnish(site: string, mark = '') {
	const { at, called, under } = names(mark);
	const { browser: admin, act } = await newAdmin(site, { email: at('theo'), name: 'Theo Exemple' });
	const everybody = ['Bob Muster', 'Clara Beispiel', 'Dan Sample', 'Eve Esempio'];
	for (const name of everybody) await signedIn(await newAccount({ email: at(name.split(' ')[0]!.toLowerCase()), name }, site), site);
	const { people } = await admin.people.listPeople({ search: mark });
	const bob = people.find((p) => p.name === 'Bob Muster')!.id;
	const groups: Record<string, string> = {};
	for (const name of ['Family', 'Reading circle', 'Workshop']) groups[name] = (await admin.people.addGroup({ name: called(name) })).id;
	const into = async (who: string, names: string[]) => {
		const { id } = people.find((p) => p.name === who)!;
		const { version } = await admin.people.getPerson({ id });
		await admin.people.setGroups({ id, version, groupIds: names.map((n) => groups[n]!) });
	};
	await into('Bob Muster', ['Family', 'Reading circle']);
	await into('Clara Beispiel', ['Family', 'Workshop']);
	await into('Dan Sample', ['Reading circle']);
	const programs: [string, string[], boolean?][] = [
		['KataLab', ['Family', 'Reading circle', 'Workshop']],
		['Field Notes', ['Family', 'Reading circle']],
		['Reading Room', ['Reading circle'], true],
		['Carpool', ['Family']],
		['Print Shop', ['Workshop']],
		['Game Night', []]
	];
	let key = '';
	for (const [name, names, all] of programs) {
		const id = under(name);
		const said = await idp('client create', { id, name, redirect: 'https://program.example.test/callback', ...(all && { everybody: true }) }, site);
		if (name === 'Field Notes') key = `${id}:${said.match(/secret \(shown once\): (\S+)/)![1]}`;
		const { program } = await admin.program.getProgram({ id });
		await admin.program.setAccess({ id, version: program!.version, access: { everybody: !!all, peopleIds: name === 'Carpool' ? [bob] : [], groupIds: names.map((n) => groups[n]!) } });
	}
	// Field Notes brings its roles, somebody gives them, and its next version wants more.
	const programId = under('Field Notes');
	const says = async (what: string, form: Record<string, string>) => {
		const headers = { Authorization: `Basic ${Buffer.from(key).toString('base64')}` };
		const res = await fetch(`${site}/permissions/${what}`, { method: 'POST', headers, body: new URLSearchParams(form) });
		expect(res.status, await res.text()).toBe(200);
	};
	await says('manifest', { manifest: JSON.stringify(list(12)) });
	// Everybody whom it lets in gets something by that, so it waited.
	await admin.rights.decideManifest({ programId, version: 12n, accept: true });
	const family = { who: { case: 'groupId', value: groups['Family']! } } as const;
	await admin.rights.giveRole({ programId, role: 'editor', holder: family, why: 'writes the diary' });
	const until = timestampFromDate(new Date(Date.now() + 2 * 86_400_000));
	await act((how) => admin.rights.giveRole({ programId, role: 'admin', holder: { who: { case: 'accountId', value: bob } }, until, why: 'moves the archive' }, how));
	await admin.rights.setOwnRole({ programId, name: 'Night shift', actions: ['notebook.read', 'notebook.export'] });
	await says('manifest', { manifest: JSON.stringify(list(13)) });
	await says('bundle', { where: 'known', reads: '3' });
	// Digest has connected itself, and reads there every night.
	const { line } = await act((how) => admin.pairing.newKey({ minutes: 60, name: 'Digest' }, how));
	const digest = (await connect(line, { software_id: 'digest' })).body.client_id!;
	const { program: joined } = await admin.program.getProgram({ id: digest });
	await admin.program.setAccess({ id: digest, version: joined!.version, access: { groupIds: [groups['Family']!] } });
	await admin.rights.giveRole({ programId, role: 'reader', holder: { who: { case: 'programId', value: digest } }, why: 'writes the summary' });
	await says('bundle', { where: 'known', reads: '3', programs_used: digest });
	const network = { name: called('Library'), ranges: ['203.0.113.0/24', '2001:db8:12::/48'] };
	await admin.rights.setNetwork({ network });
	const { networks } = await admin.rights.listRules({});
	const its = { programIds: [programId], actions: ['notebook.export'], networkIds: networks.filter((n) => n.name === network.name).map((n) => n.id) };
	await admin.rights.setRule({ rule: { name: 'Exports stay in the house', who: Rule_Who.THESE, these: [family], ...its, lately: true } });
	const rule = (await admin.rights.listRules({})).rules[0]!.rule!.id;
	await admin.people.invite({ email: at('frida'), groupIds: [groups['Family']!] });
	return { bob, groups, rule, digest };
}

/** An administrator in a browser of their own, with a passkey. */
export async function adminIn(site: string, email: string, name: string) {
	const b = await Chrome.start();
	await b.newDevice();
	const mine = await newAccount({ email, name }, site);
	await idp('account give-admin', { email: mine.email }, site);
	await b.open(`${site}/account`);
	await b.fill('E-mail', mine.email);
	await b.fill('Password', mine.password);
	await b.click('Sign in');
	await b.click('Add a passkey');
	await b.click('I have them');
	await b.open(`${site}/admin`);
	await b.sees('Confirm that it is you');
	await b.click('Use a passkey');
	await b.sees('Who may use what');
	return b;
}
