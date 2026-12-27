// Programs that connect themselves with one line (specs/012-pairing).
import { Code } from '@connectrpc/connect';
import { describe, expect, inject, it } from 'vitest';
import { PairingState, type NewKeyRequest } from '../../src/lib/gen/idp/v1/pairing_pb.js';
import { Proof } from '../../src/lib/gen/idp/v1/program_pb.js';
import { idp, newPerson, refused } from './client.js';
import { AWAY, authorize, codeFor, connect, learned, program, redeem, register } from './program.js';
import { newAdmin, site } from './protected.js';

type Wish = Partial<Pick<NewKeyRequest, 'name' | 'host' | 'renews'>>;

/** An administrator who makes lines. */
async function ada() {
	const admin = await newAdmin();
	const { pairing, program } = admin.browser;
	return {
		...admin,
		line: async (wish: Wish = {}) => {
			const made = await admin.act((how) => pairing.newKey({ minutes: 60, ...wish }, how));
			return { line: made.line, id: made.pairing!.id };
		},
		became: async (id: string) => (await pairing.getPairing({ id })).pairing!,
		program: async (id: string) => (await program.getProgram({ id })).program!
	};
}

describe('connecting with a line', () => {
	it('adds a program that nobody may use yet, and then it works (US1)', async () => {
		const a = await ada();
		const { line, id } = await a.line();
		expect(line).toMatch(new RegExp(`^${site}/#key=idpp_[A-Za-z0-9]{43}$`));
		expect((await a.browser.pairing.listPairings({})).possible).toBe(true);
		expect((await a.became(id)).state).toBe(PairingState.OPEN);

		const p = await program({}, { line });
		const became = await a.became(id);
		expect(became).toMatchObject({ state: PairingState.USED, programId: p.id });
		const open = (await a.browser.pairing.listPairings({})).pairings;
		expect(open.map((o) => o.id)).not.toContain(id);

		const its = await a.program(p.id);
		expect(its.proof).toBe(Proof.KEY);
		expect(its.settings).toMatchObject({ name: 'field_notes', pkceOptional: false });
		expect(its.connection).toMatchObject({ software: 'field_notes', softwareVersion: '1.4.0', accounts: ['link'] });
		expect(its.connection!.provedAt).toBeUndefined();

		const bob = await newPerson(site);
		expect((await p.login(bob.browser)).url.pathname).toBe('/denied');
		await idp('client allow', { id: p.id, email: bob.email }, site);
		expect(learned(await p.login(bob.browser)).claims).toMatchObject({ iss: site, aud: p.id, email: bob.email });
		expect((await a.program(p.id)).connection!.provedAt).toBeDefined();
	});

	it('works once, and only where it shall (US2)', async () => {
		const a = await ada();
		const { line, id } = await a.line({ name: 'Notes', host: 'https://program.example.test' });
		const away = await connect(line, { redirect_uris: ['https://evil.example.test/callback'] });
		expect(away).toMatchObject({ status: 403, body: { error: 'other_host' } });
		expect(await a.became(id)).toMatchObject({ state: PairingState.OPEN, refusedAt: expect.anything() });

		const first = await connect(line);
		expect(first).toMatchObject({ status: 201, body: { redirect_uris: [AWAY] } });
		// The answer was lost, and a second program finds the same line.
		expect(await connect(line, {}, first.keys)).toMatchObject({ status: 201, body: first.body });
		expect(await connect(line)).toMatchObject({ status: 401, body: { error: 'invalid_token' } });
		expect((await a.program(first.body.client_id!)).settings!.name).toBe('Notes');

		const other = await a.line();
		// A line of one tenant is none in another (T24).
		const elsewhere = other.line.replace(site, inject('url'));
		expect((await connect(elsewhere)).status).toBe(401);
		await a.browser.pairing.withdraw({ id: other.id });
		expect((await connect(other.line)).status).toBe(401);
		expect((await a.became(other.id)).state).toBe(PairingState.WITHDRAWN);
		await refused(a.browser.pairing.withdraw({ id: other.id }), Code.FailedPrecondition);
	});

	it('gives a program a new key, and nothing it had before counts (US4)', async () => {
		const a = await ada();
		const bob = await newPerson(site);
		const old = await register({ name: 'Old' }, site);
		await idp('client allow', { id: old.id, email: bob.email }, site);
		expect((await redeem(old, await codeFor(bob.browser, old.id), {}, site)).status).toBe(200);
		const waiting = await codeFor(bob.browser, old.id);

		const { line } = await a.line({ renews: old.id });
		const now = await connect(line);
		expect(now).toMatchObject({ status: 201, body: { client_id: old.id } });
		const its = await a.program(old.id);
		expect(its).toMatchObject({ proof: Proof.KEY, settings: { name: 'Old', redirects: [AWAY] } });
		expect(its.secrets).toHaveLength(1);
		expect(its.access!.peopleIds).toHaveLength(1);
		expect((await redeem(old, waiting, {}, site)).body.error).toBe('invalid_client');

		// Installed anew once more: the key of before is unknown, too.
		const again = await connect((await a.line({ renews: old.id })).line);
		expect(again.body.client_id).toBe(old.id);
		expect((await connect(line, { client_id: old.id }, now.keys)).status).toBe(401);
		// Removed: neither its key nor a used line brings it back.
		await a.browser.program.removeProgram({ id: old.id });
		expect((await connect(line, {}, again.keys)).status).toBe(401);
		expect((await bob.browser.open(authorize(old.id, {}, site))).url.pathname).toBe('/problem');
	});

	it('is for administrators, each time with a touch', async () => {
		const a = await ada();
		await a.asked((how) => a.browser.pairing.newKey({ minutes: 60 }, how));
		const bob = await newPerson(site);
		await refused(bob.browser.pairing.newKey({ minutes: 60 }), Code.PermissionDenied);
		await refused(bob.browser.pairing.listPairings({}), Code.PermissionDenied);
	});
});

// One network address may ask three times, so all of it is one test.
describe('asking without a key', () => {
	it('connects a program that somebody has the code of (US5)', async () => {
		const a = await ada();
		const { pairing, settings } = a.browser;
		const { askingLine: line } = await pairing.listPairings({});
		expect(line).toBe(`${site}/#`);
		const here = { client_name: 'Field Notes', redirect_uris: ['https://asks.example.test/callback'] };
		const ours = async () => (await pairing.listPairings({})).askings.filter((o) => o.host === 'asks.example.test');

		const first = await connect(line, here);
		expect(first.status).toBe(202);
		const code = first.body.code!;
		expect(first.body).toMatchObject({ link: `${site}/admin/connect?code=${code}`, interval: 5 });
		const [asks] = await ours();
		expect(asks).toMatchObject({ name: 'Field Notes', software: 'field_notes' });
		// The list says that somebody asks, and never the code (T47).
		expect(JSON.stringify(asks, (_, v) => (typeof v === 'bigint' ? String(v) : v))).not.toMatch(new RegExp(`${code}|${code.replace('-', '')}`));

		const bob = await newPerson(site);
		await refused(bob.browser.pairing.lookAtCode({ code }), Code.PermissionDenied);
		await refused(bob.browser.pairing.approve({ code }), Code.PermissionDenied);
		await refused(pairing.lookAtCode({ code: 'BCDF-GHJK' }), Code.NotFound);
		expect((await pairing.lookAtCode({ code: code.toLowerCase() })).asking!.host).toBe('asks.example.test');
		await a.asked((how) => pairing.approve({ code }, how));
		const { programId } = await a.act((how) => pairing.approve({ code }, how));
		expect(await connect(line, here, first.keys)).toMatchObject({ status: 201, body: { client_id: programId } });
		expect((await a.program(programId)).access).toMatchObject({ everybody: false, peopleIds: [], groupIds: [] });
		expect(await ours()).toEqual([]);

		// Another one at the same address, and somebody says no.
		const second = await connect(line, here);
		const there = await pairing.lookAtCode({ code: second.body.code! });
		expect(there.programIds).toEqual([programId]);
		await refused(a.act((how) => pairing.approve({ code: second.body.code! }, how)), Code.FailedPrecondition);
		await pairing.refuse({ id: there.asking!.id });
		expect(await connect(line, here, second.keys)).toMatchObject({ status: 403, body: { error: 'access_denied' } });

		const { settings: now } = await settings.getSettings({});
		await settings.changeSettings({ settings: { ...now!, programsMayAsk: false } });
		try {
			expect(await connect(line, here)).toMatchObject({ status: 401, body: { error: 'invalid_token' } });
			expect((await pairing.listPairings({})).askingLine).toBe('');
		} finally {
			await settings.changeSettings({ settings: { ...now!, programsMayAsk: true } });
		}
		await a.browser.program.removeProgram({ id: programId });
	});
});
