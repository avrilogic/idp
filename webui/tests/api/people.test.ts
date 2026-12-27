// What administrators do with people and programs (user stories 2 and 3).
import { Code } from '@connectrpc/connect';
import { describe, expect, it } from 'vitest';
import { Proof } from '../../src/lib/gen/idp/v1/program_pb.js';
import { idp, mailsTo, newPerson, refused, type Browser } from './client.js';
import { AWAY, authorize, codeFor, redeem, userInfo } from './program.js';
import { newAdmin, site } from './protected.js';

/** The person as the administrator sees them, with the version for a change. */
async function seen(b: Browser, email: string) {
	const { people } = await b.people.listPeople({ search: email });
	expect(people).toHaveLength(1);
	const { person, version } = await b.people.getPerson({ id: people[0]!.id });
	return { ...person!, version };
}

const claims = (token: unknown) => JSON.parse(Buffer.from(String(token).split('.')[1]!, 'base64url').toString());

/** A program that an administrator has registered. */
async function newProgram(admin: Awaited<ReturnType<typeof newAdmin>>) {
	const id = `p-${crypto.randomUUID()}`;
	const settings = { name: 'Nextcloud', redirects: [AWAY] };
	const { secret } = await admin.act((how) => admin.browser.program.addProgram({ id, settings, proof: Proof.SECRET }, how));
	return { id, secret, settings };
}

describe('the right to administer', () => {
	it('is worth nothing without a second factor (US2.6)', async () => {
		const { browser, email } = await newPerson(site);
		await refused(browser.people.listPeople({}), Code.PermissionDenied);
		await idp('account give-admin', { email }, site);
		expect((await browser.me.getMe({})).me!.admin).toBe(true);
		const said = await refused(browser.people.listPeople({}), Code.FailedPrecondition);
		expect(said).toContain('passkey');
		await refused(browser.program.listPrograms({}), Code.FailedPrecondition);
	});

	it('is given for one touch each (US2.8)', async () => {
		const admin = await newAdmin();
		const { browser: b, asked, confirm, act } = admin;
		const [bob, eve] = await Promise.all([newPerson(site), newPerson(site)]);
		const [toBob, toEve] = [await seen(b, bob.email), await seen(b, eve.email)];
		const give = (who: typeof toBob) => (how: object) => b.people.setAdmin({ id: who.id, version: who.version, admin: true }, how);

		// A program in the browser can make the call, but not confirm it.
		const number = await asked(give(toBob));
		expect(await asked(give(toBob), { headers: { 'idp-act': number } })).not.toBe(number);
		expect((await seen(b, bob.email)).admin).toBe(false);

		// What was confirmed is good for this person, and once.
		const how = await confirm(await asked(give(toBob)));
		await asked(give(toEve), how);
		await asked(give(toBob), how);
		await act(give(toBob));
		expect((await seen(b, bob.email)).admin).toBe(true);
		expect((await seen(b, eve.email)).admin).toBe(false);
		expect((await mailsTo(bob.email))[0]!.Subject).toBe('You are an administrator now');

		// Of another administrator it is worth nothing.
		const other = await newAdmin();
		const foreign = await confirm(await asked(give(toEve)));
		await other.asked((h) => other.browser.people.setAdmin({ id: toEve.id, version: toEve.version, admin: true }, h), foreign);
	});

	it('is not for oneself', async () => {
		const { browser: b, email, act } = await newAdmin();
		const me = await seen(b, email);
		await refused(
			act((how) => b.people.setAdmin({ id: me.id, version: me.version, admin: false }, how)),
			Code.FailedPrecondition
		);
		await refused(b.people.suspendPerson({ id: me.id }), Code.FailedPrecondition);
	});
});

describe('people', () => {
	it('are out when they are suspended (US3.3)', async () => {
		const [admin, ada] = await Promise.all([newAdmin(), newPerson(site)]);
		const { id, suspended } = await seen(admin.browser, ada.email);
		expect(suspended).toBe(false);
		await admin.browser.people.suspendPerson({ id });
		await refused(ada.browser.me.getMe({}), Code.Unauthenticated);
		await refused(ada.browser.enter(ada), Code.FailedPrecondition);
		expect((await seen(admin.browser, ada.email)).suspended).toBe(true);
		await admin.browser.people.resumePerson({ id });
		await ada.browser.enter(ada);
	});

	it('have a username and groups, and programs learn only theirs', async () => {
		const [admin, ada] = await Promise.all([newAdmin(), newPerson(site)]);
		const b = admin.browser;
		const add = async (name: string) => (await b.people.addGroup({ name: `${name} ${crypto.randomUUID()}` })).id;
		const [family, work] = [await add('family'), await add('work')];
		const username = `ada-${crypto.randomUUID().slice(0, 8)}`;
		const { id, version } = await seen(b, ada.email);
		await b.people.setUsername({ id, version, username });
		// Two administrators at once: the second looks again.
		await refused(b.people.setGroups({ id, version, groupIds: [family] }), Code.Aborted);
		await b.people.setGroups({ id, version: version + 1n, groupIds: [family, work] });

		const p = await newProgram(admin);
		const scope = { scope: 'openid profile groups' };
		expect((await ada.browser.open(authorize(p.id, scope, site))).url.pathname).toBe('/denied');
		const { program } = await b.program.getProgram({ id: p.id });
		const access = { groupIds: [family] };
		await b.program.setAccess({ id: p.id, version: program!.version, access });
		const { body } = await redeem(p, await codeFor(ada.browser, p.id, scope), {}, site);
		const { groups } = await b.people.listGroups({});
		const name = groups.find((g) => g.id === family)!.name;
		expect(claims(body.id_token)).toMatchObject({ preferred_username: username, groups: [name] });
		expect((await userInfo(body.access_token, site)).status).toBe(200);

		// Out of the group is out of the program, at once.
		await b.people.setGroups({ id, version: version + 2n, groupIds: [work] });
		expect((await userInfo(body.access_token, site)).status).toBe(401);
		await ada.browser.me.getMe({});
	});
});

describe('programs', () => {
	it('are not changed over a change of somebody else (US3.4)', async () => {
		const admin = await newAdmin();
		const { browser: b, act } = admin;
		const { id, secret, settings } = await newProgram(admin);
		expect(secret).toBeTruthy();
		const read = (await b.program.getProgram({ id })).program!;
		expect(read).toMatchObject({ settings, proof: Proof.SECRET, access: { everybody: false }, version: 1n });
		const change = (name: string) =>
			act((how) => b.program.changeProgram({ id, version: read.version, settings: { ...settings, name } }, how));
		await change('Cloud');
		await refused(change('Files'), Code.Aborted);
		const { programs } = await b.program.listPrograms({});
		expect(programs.find((p) => p.id === id)!.settings!.name).toBe('Cloud');

		// Two secrets at a time, so that a program can change to the new one.
		const { secret: next } = await act((how) => b.program.newSecret({ id }, how));
		expect(next).not.toBe(secret);
		expect((await b.program.getProgram({ id })).program!.secrets).toHaveLength(2);
		await b.program.removeProgram({ id });
		await refused(b.program.getProgram({ id }), Code.NotFound);
	});
});
