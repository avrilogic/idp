// What people may do inside programs (specs/004-permissions, US1 to US7).
import type { CallOptions } from '@connectrpc/connect';
import { Code } from '@connectrpc/connect';
import { describe, expect, it } from 'vitest';
import { exportJWK } from 'jose';
import { Fact_Step, Level, Needed, Rule_Who, Somebody_Kind, type Effect } from '../../src/lib/gen/idp/v1/rights_pb.js';
import { idp, newPerson, refused } from './client.js';
import { AWAY, authorize, codeFor, connect, redeem, register, userInfo } from './program.js';
import { newAdmin, site } from './protected.js';

/** The manifest of an invented program. */
const notes = {
	manifest: 1,
	software: 'field_notes',
	version: 12,
	title: 'Field Notes',
	actions: {
		'notebook.read': { title: 'Read notebooks', level: 'read' },
		'page.edit': { title: 'Write pages', level: 'change' },
		'notebook.delete': { title: 'Delete a notebook', level: 'change' },
		'people.manage': { title: 'Manage people', level: 'manage', person_only: true }
	},
	roles: {
		reader: { title: 'Reader', actions: ['notebook.read'], everyone: true },
		editor: { title: 'Editor', includes: ['reader'], actions: ['page.edit'] },
		admin: { title: 'Administrator', includes: ['editor'], actions: ['people.manage'] }
	}
};
type Manifest = typeof notes;

interface Bundle {
	epoch: number;
	version: number;
	manifest: number;
	roles: Record<string, string[]>;
	people: Record<string, { role: string; until?: number }[]>;
	rules: { id: string; who: unknown; unless: Record<string, unknown>[] }[];
	/** With `reads=3`: the programs that have a role in it. */
	audience?: string;
	programs?: Record<string, { name: string; keys: object[]; roles: { id: string; role: string }[] }>;
}

/** A program that asks idp for the rights in it. */
async function fieldNotes(manifest: Manifest | null = notes) {
	const { id, secret } = await register({ name: 'Field Notes' }, site);
	const ask = (path: string, form: Record<string, string>, proof = secret!) => {
		const headers = { Authorization: `Basic ${Buffer.from(`${id}:${proof}`).toString('base64')}` };
		return fetch(`${site}/permissions/${path}`, { method: 'POST', headers, body: new URLSearchParams(form) });
	};
	const send = async (m: object | string) => {
		const res = await ask('manifest', { manifest: typeof m === 'string' ? m : JSON.stringify(m) });
		return { status: res.status, body: (await res.json()) as Record<string, unknown> };
	};
	const fetchAll = async () => {
		const res = await ask('bundle', {});
		expect(res.status).toBe(200);
		return (await res.json()) as Bundle;
	};
	/**
	 * Waits for news as a program does, until they are the ones meant: who
	 * administers idp is in there too, and other tests add administrators.
	 */
	const hears = async (has: Bundle, meant: (b: Bundle) => boolean, reads = '1') => {
		for (let now = has; ; ) {
			const res = await ask('bundle', { have: `${now.epoch}.${now.version}`, wait: '25', reads });
			expect(res.status).toBe(200);
			now = (await res.json()) as Bundle;
			if (meant(now)) return now;
		}
	};
	/** What somebody can do there, as the program would count it. */
	const can = async (who: string) => {
		const b = await fetchAll();
		const mine = b.people[who];
		return mine && [...new Set([...b.roles.reader!, ...mine.flatMap((g) => b.roles[g.role]!)])].sort();
	};
	if (manifest) expect(await send(manifest)).toEqual({ status: 200, body: { state: 'accepted', version: manifest.version } });
	return { id, secret, ask, send, fetch: fetchAll, hears, can };
}

async function newGroup(b: Awaited<ReturnType<typeof newAdmin>>['browser'], name: string) {
	return (await b.people.addGroup({ name: `${name} ${crypto.randomUUID()}` })).id;
}

/** How long `weighed` tries, below the time a test has. */
const PATIENCE = 45_000;
const long = { timeout: PATIENCE + 15_000 };

/** One is enough: a passkey takes time. */
const admin = await newAdmin();

/**
 * Reads the effect and makes the change; once more if rights changed in between. Every new account of
 * another test changes them, so on a slow machine this goes on until the other files are done.
 */
async function weighed<T>(weigh: () => Promise<T & { seen: bigint }>, change: (seen: bigint) => Promise<unknown>) {
	for (const end = Date.now() + PATIENCE; ; ) {
		const read = await weigh();
		try {
			await change(read.seen);
			return read;
		} catch (e) {
			if (Date.now() > end || !String(e).includes('rights were changed')) throw e;
		}
	}
}

const idOf = async (p: Awaited<ReturnType<typeof newPerson>>) => (await p.browser.me.getMe({})).me!.id;
const person = (id: string) => ({ who: { case: 'accountId', value: id } }) as const;
const group = (id: string) => ({ who: { case: 'groupId', value: id } }) as const;

/** `Bob: +page.edit`, for what is different in one program. */
function told(effect: Effect | undefined, program: string) {
	const p = effect?.programs.find((p) => p.programId === program);
	if (!p) return null;
	const people = (all: { id: string }[]) => all.map((who) => who.id).sort();
	const shifts = (all: typeof p.gains) => Object.fromEntries(all.map((s) => [s.action!.name, people(s.people)]));
	return { letIn: people(p.letIn), shutOut: people(p.shutOut), gains: shifts(p.gains), loses: shifts(p.loses), manages: p.manages };
}

describe.concurrent('roles', long, () => {
	it('are given to a group, and the program hears of it (US1.1, US1.7)', async () => {
		const [bob, dan, p] = await Promise.all([newPerson(site), newPerson(site), fieldNotes()]);
		const b = admin.browser;
		const [family, bobId, danId] = [await newGroup(b, 'family'), await idOf(bob), await idOf(dan)];
		const { version } = await b.people.getPerson({ id: bobId });
		await b.people.setGroups({ id: bobId, version, groupIds: [family] });
		const before = await p.fetch();
		expect(before.people).toEqual({});

		// It asks what is new, and waits.
		const waiting = p.hears(before, (b) => bobId in b.people);
		const give = { programId: p.id, role: 'editor', holder: group(family), why: 'writes the diary' };
		const read = await weighed(
			() => b.rights.weigh({ change: { case: 'giveRole', value: give } }),
			(seen) => b.rights.giveRole({ ...give, seen })
		);
		expect(read.confirm).toBe(false);
		// Bob is let in by it: he does not have to be let in once more (US1.2).
		expect(told(read.effect, p.id)).toMatchObject({ letIn: [bobId], gains: { 'notebook.read': [bobId], 'page.edit': [bobId] }, manages: false });
		const given = Date.now();
		let after = await waiting;
		expect(Date.now() - given).toBeLessThan(2000);
		expect(after).toMatchObject({ epoch: before.epoch, manifest: 12 });
		expect(after.version).toBeGreaterThan(before.version);
		expect(after.people[bobId]).toMatchObject([{ role: 'editor' }]);
		expect(await p.can(danId)).toBeUndefined();

		const { programs } = await b.rights.listRights({ programId: p.id });
		expect(programs[0]!.heard!.arrived).toBe(false);
		const now = await (async () => {
			for (;;) {
				const same = await p.ask('bundle', { have: `${after.epoch}.${after.version}`, mode: 'compare' });
				if (same.status === 200) after = (await same.json()) as Bundle;
				else expect([same.status, same.headers.get('idp-bundle')]).toEqual([204, `${after.epoch}.${after.version}`]);
				const [now] = (await b.rights.listRights({ programId: p.id })).programs;
				if (now!.heard!.arrived) return now;
			}
		})();
		expect(now!.heard).toMatchObject({ arrived: true, compares: true });
		expect(now!.grants).toMatchObject([{ role: 'editor', why: 'writes the diary', givenBy: await idOf(admin) }]);
		expect(now!.roles.map((r) => [r.title, r.everyone, r.actions])).toEqual([
			['Reader', true, ['notebook.read']],
			['Editor', false, ['notebook.read', 'page.edit']],
			['Administrator', false, ['notebook.read', 'page.edit', 'people.manage']]
		]);
	});

	it('let somebody in, and out again when the last one goes (US1.5, US1.6)', async () => {
		const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const [b, id] = [admin.browser, await idOf(bob)];
		expect((await bob.browser.open(authorize(p.id, {}, site))).url.pathname).toBe('/denied');
		const family = await newGroup(b, 'family');
		await b.people.setGroups({ id, version: (await b.people.getPerson({ id })).version, groupIds: [family] });
		await b.rights.giveRole({ programId: p.id, role: 'editor', holder: group(family) });
		await b.rights.giveRole({ programId: p.id, role: 'editor', holder: person(id) });
		const { body } = await redeem(p, await codeFor(bob.browser, p.id), {}, site);

		const grants = async () => (await b.rights.listRights({ programId: p.id })).programs[0]!.grants;
		const own = (await grants()).find((g) => g.holder!.who.case === 'accountId')!;
		const read = await weighed(
			() => b.rights.weigh({ change: { case: 'takeRole', value: { grantId: own.id } } }),
			(seen) => b.rights.takeRole({ grantId: own.id, seen })
		);
		expect(read.effect!.programs).toEqual([]);
		expect(read.stays.map((s) => [s.who!.id, s.action!.name, s.by!.holder!.who.case])).toEqual([
			[id, 'notebook.read', 'groupId'],
			[id, 'page.edit', 'groupId']
		]);
		expect((await userInfo(body.access_token, site)).status).toBe(200);

		const [last] = await grants();
		const out = await b.rights.weigh({ change: { case: 'takeRole', value: { grantId: last!.id } } });
		expect(out.confirm).toBe(false);
		expect(told(out.effect, p.id)).toMatchObject({ shutOut: [id], loses: { 'page.edit': [id] } });
		await b.rights.takeRole({ grantId: last!.id });
		expect((await userInfo(body.access_token, site)).status).toBe(401);
		expect(await p.can(id)).toBeUndefined();
		await refused(b.rights.takeRole({ grantId: last!.id }), Code.NotFound);
	});

	it('end by themselves, with the reason kept (US1.3)', async () => {
		const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const [b, id] = [admin.browser, await idOf(bob)];
		const end = BigInt(Math.floor(Date.now() / 1000) + 3600);
		const give = { programId: p.id, role: 'editor', holder: person(id), until: { seconds: end }, why: 'moves the archive' };
		await b.rights.giveRole(give);
		expect((await p.fetch()).people[id]).toMatchObject([{ role: 'editor', until: Number(end) }]);
		const { entries } = await b.log.listEntries({ action: 'role.give' });
		expect(entries.find((e) => e.object === `client:${p.id}`)!.after).toContain('Editor');
		expect(entries.find((e) => e.object === `client:${p.id}`)!.after).toContain('(moves the archive)');
		await refused(b.rights.giveRole({ ...give, until: { seconds: 1n } }), Code.InvalidArgument);
	});
});

describe.concurrent('the effect', long, () => {
	it('is confirmed when somebody gets more to manage, whichever way (US6.1 to US6.3)', async () => {
		const [dan, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const [b, id] = [admin.browser, await idOf(dan)];
		const family = await newGroup(b, 'family');
		const give = { programId: p.id, role: 'admin', holder: group(family) };
		// To an empty group: whoever comes in later is weighed then.
		await b.rights.giveRole(give);

		const version = async () => (await b.people.getPerson({ id })).version;
		const change = { id, version: await version(), groupIds: [family] };
		const read = await weighed(
			() => b.rights.weigh({ change: { case: 'setGroups', value: change } }),
			async (seen) => {
				const call = (how: CallOptions) => b.people.setGroups({ ...change, seen }, how);
				await admin.asked(call);
				expect(await p.can(id)).toBeUndefined();
				await admin.act(call);
			}
		);
		expect(read.confirm).toBe(true);
		expect(told(read.effect, p.id)).toMatchObject({ letIn: [id], manages: true });
		expect(await p.can(id)).toContain('people.manage');

		const email = `p-${crypto.randomUUID()}@example.test`;
		await admin.asked((how) => b.people.invite({ email, groupIds: [family] }, how));
		const own = { programId: p.id, name: 'Night shift', actions: ['notebook.read'] };
		await b.rights.setOwnRole(own);
		const [role] = (await b.rights.listRights({ programId: p.id })).programs[0]!.roles.filter((r) => r.own);
		await b.rights.giveRole({ programId: p.id, role: role!.id, holder: { who: { case: 'everybody', value: true } } });
		await admin.asked((how) => b.rights.setOwnRole({ ...own, role: role!.id, actions: ['notebook.read', 'people.manage'] }, how));
		await b.rights.setOwnRole({ ...own, role: role!.id, actions: ['notebook.read', 'page.edit'] });
		// Out of the group costs no touch.
		await b.people.setGroups({ id, version: await version(), groupIds: [] });
		expect(await p.can(id)).toEqual(['notebook.read', 'page.edit']);
		await b.rights.removeOwnRole({ role: role!.id });
		expect(await p.can(id)).toBeUndefined();
	});

	it('was read for one state only (US6.4)', async () => {
		const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const [b, id] = [admin.browser, await idOf(bob)];
		const give = { programId: p.id, role: 'editor', holder: person(id) };
		const { seen } = await b.rights.weigh({ change: { case: 'giveRole', value: give } });
		await b.rights.giveRole({ ...give, role: 'reader' });
		expect(await refused(b.rights.giveRole({ ...give, seen }), Code.Aborted)).toContain('changed');
		expect(await p.can(id)).toEqual(['notebook.read']);
	});

	it('is for administrators', async () => {
		const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const b = bob.browser;
		const give = { programId: p.id, role: 'admin', holder: person(await idOf(bob)) };
		await refused(b.rights.giveRole(give), Code.PermissionDenied);
		await refused(b.rights.weigh({ change: { case: 'giveRole', value: give } }), Code.PermissionDenied);
		await refused(b.rights.listRights({}), Code.PermissionDenied);
	});
});

describe.concurrent('a new version of a program', () => {
	it('waits when somebody would get more by it (US4)', async () => {
		const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const [b, id] = [admin.browser, await idOf(bob)];
		await b.rights.giveRole({ programId: p.id, role: 'editor', holder: person(id) });
		const with_ = (version: number, editor: string[]) => ({
			...notes,
			version,
			roles: { ...notes.roles, editor: { ...notes.roles.editor, actions: editor } }
		});
		// Something in no role yet, and something less.
		expect((await p.send(with_(13, []))).body).toEqual({ state: 'accepted', version: 13 });
		expect(await p.can(id)).toEqual(['notebook.read']);
		const more = with_(14, ['page.edit', 'notebook.delete']);
		for (let i = 0; i < 2; i++) {
			expect((await p.send(more)).body).toEqual({ state: 'waiting', version: 14, accepted: 13 });
		}
		const rights = async () => (await b.rights.listRights({ programId: p.id })).programs[0]!;
		const { waiting, version } = await rights();
		expect([version, waiting!.version, waiting!.putOff]).toEqual([13n, 14n, false]);
		expect(told(waiting!.effect, p.id)!.gains).toEqual({ 'page.edit': [id], 'notebook.delete': [id] });
		const decide = { programId: p.id, version: 14n };
		await b.rights.decideManifest({ ...decide, accept: false });
		expect((await rights()).waiting!.putOff).toBe(true);
		expect(await p.can(id)).toEqual(['notebook.read']);
		await b.rights.decideManifest({ ...decide, accept: true });
		expect((await rights()).waiting).toBeUndefined();
		expect(await p.can(id)).toEqual(['notebook.delete', 'notebook.read', 'page.edit']);

		expect((await p.send(notes)).body).toEqual({ state: 'older', version: 12, accepted: 14 });
		expect(await p.send(with_(14, []))).toEqual({ status: 409, body: { error: 'same version, other content' } });
		expect(await p.send({ ...notes, software: 'other', version: 20 })).toEqual({
			status: 409,
			body: { error: 'other software', accepted: 'field_notes' }
		});
	});

	it('hears of all its mistakes (US4.5)', async () => {
		const p = await fieldNotes();
		const bad = {
			...notes,
			version: 13,
			roles: { reader: { title: 'Reader', actions: ['notebook.raed'] }, editor: { title: '', includes: ['nobody'], actions: [] } }
		};
		const { status, body } = await p.send(bad);
		expect(status).toBe(422);
		const errors = body.errors as { at: string; says: string }[];
		expect(errors.map((e) => e.at)).toEqual(expect.arrayContaining(['/roles/reader/actions/0', '/roles/editor/includes/0']));
		const [rights] = (await admin.browser.rights.listRights({ programId: p.id })).programs;
		expect(rights!.version).toBe(12n);
		expect(rights!.failed!.mistakes.map((m) => m.at)).toEqual(errors.map((e) => e.at));
		expect((await p.send('{')).status).toBe(422);
		expect((await p.send(' '.repeat(257 * 1024))).status).toBe(422);
	});
});

describe.concurrent('programs', () => {
	it('prove themselves, and get only their own', async () => {
		const [p, other, open] = await Promise.all([fieldNotes(), fieldNotes(null), register({ public: true }, site)]);
		expect((await p.ask('bundle', {}, 'wrong')).status).toBe(401);
		expect((await p.ask('manifest', { manifest: JSON.stringify(notes) }, 'wrong')).status).toBe(401);
		expect((await other.ask('bundle', {})).status).toBe(404);
		// One that keeps nothing secret: anybody could take its name.
		const form = new URLSearchParams({ client_id: open.id });
		expect((await fetch(`${site}/permissions/bundle`, { method: 'POST', body: form })).status).toBe(401);
		expect((await p.ask('bundle', { have: 'x' })).status).toBe(400);
	});

	it('may ask four times at once', async ({ expect }) => {
		const p = await fieldNotes();
		const { epoch, version } = await p.fetch();
		const stop = new AbortController();
		const headers = { Authorization: `Basic ${Buffer.from(`${p.id}:${p.secret}`).toString('base64')}` };
		const body = () => new URLSearchParams({ have: `${epoch}.${version}`, wait: '25' });
		const wait = () => fetch(`${site}/permissions/bundle`, { method: 'POST', headers, body: body(), signal: stop.signal });
		const five = Array.from({ length: 5 }, () => wait().then((r) => r.status, () => 0));
		expect(await Promise.any(five)).toBe(429);
		stop.abort();
		expect((await Promise.all(five)).filter((s) => s === 0)).toHaveLength(4);
		// Whoever hangs up makes room. The number may be a new one by now.
		await expect.poll(async () => (await p.ask('bundle', { have: `${epoch}.${version}`, wait: '1' })).status, { timeout: 5000 }).not.toBe(429);
	});
});

describe.concurrent('why', () => {
	it('somebody can or cannot, step by step (US2, US3)', async () => {
		const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
		const [b, id] = [admin.browser, await idOf(bob)];
		const ask = async (action: string, byKey = false) => {
			const why = await b.rights.whyNot({ programId: p.id, accountId: id, action, byKey });
			return { ...why, steps: why.facts.map((f) => `${Fact_Step[f.step]} ${f.ok}`) };
		};
		// It has not asked for its rights yet, so it would refuse everybody.
		expect((await ask('page.edit')).steps).toEqual(['FRESH false']);
		await p.fetch();
		expect((await ask('page.edit')).steps).toEqual(['FRESH true', 'KNOWN true', 'LET_IN false']);
		const family = await newGroup(b, 'family');
		await b.people.setGroups({ id, version: (await b.people.getPerson({ id })).version, groupIds: [family] });
		await b.rights.giveRole({ programId: p.id, role: 'editor', holder: group(family) });
		const can = await ask('page.edit');
		expect(can.yes).toBe(true);
		expect(can.facts.at(-1)!.through).toMatchObject({ title: 'Editor', holder: group(family) });
		const cannot = await ask('people.manage');
		expect(cannot.yes).toBe(false);
		expect(cannot.roles.map((r) => r.title)).toEqual(['Administrator']);

		const { programs } = await b.rights.getHolderRights({ who: person(id).who });
		const mine = programs.find((r) => r.programId === p.id)!;
		expect(mine.actions.map((a) => [a.title, a.level])).toEqual([
			['Read notebooks', Level.READ],
			['Write pages', Level.CHANGE]
		]);
		expect(mine.roles.map((r) => [r.title, r.holder?.who.case])).toEqual(expect.arrayContaining([['Editor', 'groupId'], ['Reader', undefined]]));
		const its = (await b.rights.getHolderRights({ who: group(family).who })).programs;
		expect(its.map((r) => r.programId)).toEqual([p.id]);

		// What was taken is remembered for a while.
		const [grant] = (await b.rights.listRights({ programId: p.id })).programs[0]!.grants;
		await b.rights.takeRole({ grantId: grant!.id });
		const had = await ask('page.edit');
		expect(had.yes).toBe(false);
		expect(had.had).toMatchObject([{ role: { title: 'Editor' }, takenBy: await idOf(admin) }]);
	});

	it('is not told about people of another tenant (T24)', async () => {
		const [p, stranger] = await Promise.all([fieldNotes(), newPerson()]);
		const give = { programId: p.id, role: 'editor', holder: person(await idOf(stranger)) };
		await refused(admin.browser.rights.giveRole(give), Code.NotFound);
		const { id } = await register({}, undefined);
		await refused(admin.browser.rights.listRights({ programId: id }), Code.NotFound);
	});
});

/** One after the other: they touch the same passkey. */
describe('rules', long, () => {
	const passkey = { signed_in_with: 'passkey' };
	/** Everybody may manage in one program only from the documentation, or with a passkey. */
	const ruled = (p: { id: string }, networkIds: string[]) => ({
		name: `Managing ${p.id}`,
		who: Rule_Who.EVERYBODY,
		level: Level.MANAGE,
		programIds: [p.id],
		networkIds,
		with: Needed.PASSKEY
	});
	const newNetwork = async (ranges: string[]) => {
		const name = `Home ${crypto.randomUUID()}`;
		await admin.browser.rights.setNetwork({ network: { name, ranges } });
		return (await admin.browser.rights.listRules({})).networks.find((n) => n.name === name)!;
	};
	const theRule = async (p: { id: string }) => (await admin.browser.rights.listRules({})).rules.find((r) => r.rule!.programIds.includes(p.id));

	it('say what they take before they do, and why something is refused (US8.1, US8.4)', async () => {
		const [bob, p, home] = await Promise.all([newPerson(site), fieldNotes(), newNetwork(['203.0.113.0/24', '2001:db8:12::1'])]);
		const [b, id, me] = [admin.browser, await idOf(bob), await idOf(admin)];
		expect(home.ranges).toEqual(['203.0.113.0/24', '2001:db8:12::1/128']);
		for (const who of [id, me]) await admin.act((how) => b.rights.giveRole({ programId: p.id, role: 'admin', holder: person(who) }, how));

		const rule = ruled(p, [home.id]);
		const read = await weighed(
			() => b.rights.weigh({ change: { case: 'setRule', value: { rule } } }),
			(seen) => b.rights.setRule({ rule, seen })
		);
		expect(read.confirm).toBe(false);
		const [here] = read.effect!.programs;
		expect(here).toMatchObject({ programId: p.id, gains: [], loses: [], nobodyManages: false });
		expect(here!.stricter.map((s) => [s.action!.name, s.people.map((who) => who.id).sort()])).toEqual([['people.manage', [id, me].sort()]]);
		// The administrator has a passkey, so nothing changes for them.
		expect(read.fromHere).toEqual([]);
		const { rule: made, concerns, madeBy } = (await theRule(p))!;
		expect([concerns.sort(), madeBy]).toEqual([[id, me].sort(), me]);

		const ask = async (how: object) => {
			const said = await b.rights.whyNot({ programId: p.id, accountId: id, action: 'people.manage', ...how });
			return { ...said, rule: said.facts.find((f) => f.step === Fact_Step.RULE)! };
		};
		// Whoever never fetched their rights may not manage by them, whatever a rule says.
		await p.fetch();
		// Nobody has said that the program knows where people are.
		const outside = await ask({ networkId: home.id });
		expect([outside.yes, outside.needs, outside.rule.ruleId, outside.rule.ok]).toEqual([false, Needed.PASSKEY, made!.id, false]);
		expect(outside.rule.conditions.map((c) => [c.is, c.met])).toEqual([
			[{ case: 'networkId', value: home.id }, false],
			[{ case: 'with', value: Needed.PASSKEY }, false]
		]);
		expect((await ask({ with: Needed.PASSKEY })).yes).toBe(true);
		const [mine] = (await b.rights.getHolderRights({ who: person(id).who })).programs.filter((r) => r.programId === p.id);
		expect(mine!.actions.map((a) => a.name)).toContain('people.manage');
		expect(mine!.limits.map((l) => [l.ruleId, l.actions.map((a) => a.name)])).toEqual([[made!.id, ['people.manage']]]);
	});

	it('count a network only where an administrator has said so (US8.3, T42)', async () => {
		const [p, home] = await Promise.all([fieldNotes(), newNetwork(['203.0.113.0/24'])]);
		const b = admin.browser;
		await b.rights.setRule({ rule: ruled(p, [home.id]) });
		const about = async () => {
			const { programs } = await b.rights.listRights({ programId: p.id });
			return [programs[0]!.knowsWhere, programs[0]!.heard?.tellsWhere];
		};
		// That the program says it, is not enough.
		const said = await p.ask('bundle', { where: 'known' });
		expect(((await said.json()) as Bundle).rules).toMatchObject([{ who: 'everybody', unless: [passkey] }]);
		expect(await about()).toEqual([false, true]);

		const knows = { programId: p.id, yes: true };
		await b.rights.setKnowsWhere(knows);
		expect((await p.fetch()).rules).toMatchObject([{ unless: [{ network: ['203.0.113.0/24'] }, passkey] }]);
		expect(await about()).toEqual([true, false]);
		const { entries } = await b.log.listEntries({ action: 'client.knows_where' });
		expect(entries.find((e) => e.object === `client:${p.id}`)).toMatchObject({ before: 'no network counts', after: expect.stringContaining('networks count') });
		await b.rights.setKnowsWhere({ ...knows, yes: false });
		expect((await p.fetch()).rules).toMatchObject([{ unless: [passkey] }]);

		// What a rule names stays.
		await refused(b.rights.removeNetwork({ id: home.id }), Code.FailedPrecondition);
		await refused(b.rights.setNetwork({ network: { name: 'Everywhere', ranges: ['somewhere'] } }), Code.InvalidArgument);
	});

	it('say what whoever makes one cannot do any more, and that nobody is left (US8.5)', async () => {
		const p = await fieldNotes();
		const [b, me] = [admin.browser, await idOf(admin)];
		await admin.act((how) => b.rights.giveRole({ programId: p.id, role: 'admin', holder: person(me) }, how));
		const { address } = await b.rights.listRules({});
		const [mine, elsewhere] = [await newNetwork([address]), await newNetwork(['198.51.100.0/24'])];
		expect((await b.rights.listRules({})).here).toContain(mine.id);
		const at = (rule: object) => b.rights.weigh({ change: { case: 'setRule', value: { rule: { ...ruled(p, []), ...rule } } } });

		const never = await at({ with: Needed.UNSPECIFIED });
		expect(never.effect!.programs[0]).toMatchObject({ programId: p.id, nobodyManages: true });
		// Without a word about it, nobody there is in any network: so too with one.
		const from = (n: { id: string }) => at({ with: Needed.UNSPECIFIED, networkIds: [n.id] });
		expect((await from(mine)).effect!.programs[0]!.nobodyManages).toBe(true);

		await b.rights.setKnowsWhere({ programId: p.id, yes: true });
		expect(await from(mine)).toMatchObject({ fromHere: [], effect: { programs: [{ nobodyManages: false }] } });
		const out = await from(elsewhere);
		expect(out.effect!.programs[0]!.stricter).toHaveLength(1);
		expect(out.fromHere.map((h) => [h.programId, h.needs, h.actions.map((a) => a.name)])).toEqual([[p.id, Needed.UNSPECIFIED, ['people.manage']]]);
	});

	it('are taken back only with a touch: that opens something (T40)', async () => {
		const p = await fieldNotes();
		const [b, me] = [admin.browser, await idOf(admin)];
		await admin.act((how) => b.rights.giveRole({ programId: p.id, role: 'admin', holder: person(me) }, how));
		await b.rights.setRule({ rule: ruled(p, []) });
		const { id } = (await theRule(p))!.rule!;
		const read = await b.rights.weigh({ change: { case: 'removeRule', value: { id } } });
		expect(read.confirm).toBe(true);
		expect(read.effect!.programs[0]!.freer.map((s) => s.action!.name)).toEqual(['people.manage']);
		await admin.asked((how) => b.rights.removeRule({ id }, how));
		// So does what makes one weaker, by whatever it is.
		await admin.asked((how) => b.rights.setRule({ rule: { ...ruled(p, []), id, with: Needed.SECOND_FACTOR } }, how));
		await admin.act((how) => b.rights.removeRule({ id }, how));
		expect(await theRule(p)).toBeUndefined();
		expect((await p.fetch()).rules).toEqual([]);
		await refused(b.rights.removeRule({ id }), Code.NotFound);
	});

	it('a program can ask for a proof itself (T39)', async () => {
		const proving = structuredClone(notes);
		Object.assign(proving.actions['people.manage'], { proof: 'second_factor' });
		const p = await fieldNotes(proving);
		const [b, me] = [admin.browser, await idOf(admin)];
		await admin.act((how) => b.rights.giveRole({ programId: p.id, role: 'admin', holder: person(me) }, how));
		await p.fetch();
		const ask = (how: object) => b.rights.whyNot({ programId: p.id, accountId: me, action: 'people.manage', ...how });
		expect(await ask({ with: Needed.PASSKEY })).toMatchObject({ yes: false, needs: Needed.SECOND_FACTOR });
		expect((await ask({ with: Needed.PASSKEY, lately: true })).facts.at(-1)).toMatchObject({ step: Fact_Step.PROOF, ok: true, proof: Needed.SECOND_FACTOR });
		// Without it the next version is weaker, and waits (US4.4).
		expect((await p.send({ ...notes, version: 13 })).body).toMatchObject({ state: 'waiting' });
	});
});

it('the command line lets in as before', async () => {
	const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
	await idp('client allow', { id: p.id, email: bob.email }, site);
	expect(await p.can(await idOf(bob))).toEqual(['notebook.read']);
	expect((await bob.browser.open(authorize(p.id, {}, site))).url.origin).toBe(new URL(AWAY).origin);
});

it('a program knows of a change within two seconds, 100 times (FR-309)', async () => {
	const [bob, p] = await Promise.all([newPerson(site), fieldNotes()]);
	const [b, id] = [admin.browser, await idOf(bob)];
	let has = await p.fetch();
	const took: number[] = [];
	for (let i = 0; i < 100; i++) {
		const waiting = p.hears(has, (b) => id in b.people === (i % 2 === 0));
		if (i % 2 === 0) await b.rights.giveRole({ programId: p.id, role: 'editor', holder: person(id) });
		else {
			const [grant] = (await b.rights.listRights({ programId: p.id })).programs[0]!.grants;
			await b.rights.takeRole({ grantId: grant!.id });
		}
		const done = performance.now();
		has = await waiting;
		took.push(Math.max(0, performance.now() - done));
	}
	took.sort((x, y) => x - y);
	console.log(`a change arrives after ${took[50]!.toFixed(0)} ms, the slowest of 100 after ${took[99]!.toFixed(0)} ms`);
	expect(took[99]).toBeLessThan(2000);
}, 60_000);

/** What a program does in another one with nobody in front of it (specs/016-service-identity). */
describe('a program for itself', long, () => {
	const b = admin.browser;
	const itself = (id: string) => ({ who: { case: 'programId', value: id } }) as const;
	/** One that connects itself with a line, so it has a key of its own. */
	async function digest(renews = '') {
		const { line } = await admin.act((how) => b.pairing.newKey({ minutes: 60, name: renews ? '' : 'Digest', renews }, how));
		const { body, keys } = await connect(line);
		const { kty, crv, x, y } = await exportJWK(keys.publicKey);
		return { id: body.client_id!, key: { crv, kty, x, y } };
	}
	const rightsIn = async (programId: string) => (await b.rights.listRights({ programId })).programs[0]!;

	it('gets a role by name, and the other one learns its key (US1, US2.5)', async () => {
		const [p, d, plain] = [await fieldNotes(), await digest(), await register({}, site)];
		const give = { programId: p.id, role: 'reader', holder: itself(d.id), why: 'writes the summary' };
		// Whoever does not know roles of programs would do nothing with one (US1.7).
		await p.fetch();
		expect((await rightsIn(p.id)).takesPrograms).toBe(false);
		expect(await refused(b.rights.giveRole(give), Code.FailedPrecondition)).toContain('does not let other programs in yet');
		const before = (await (await p.ask('bundle', { reads: '3' })).json()) as Bundle;
		expect(before.programs).toEqual({});
		expect([(await rightsIn(p.id)).takesPrograms, (await rightsIn(d.id)).provesItself, (await rightsIn(plain.id)).provesItself]).toEqual([true, true, false]);
		expect(await refused(b.rights.giveRole({ ...give, holder: itself(plain.id) }), Code.FailedPrecondition)).toContain('no key of its own');
		await refused(b.rights.giveRole({ ...give, holder: itself(p.id) }), Code.InvalidArgument);

		const waiting = p.hears(before, (b) => d.id in b.programs!, '3');
		const read = await weighed(
			() => b.rights.weigh({ change: { case: 'giveRole', value: give } }),
			(seen) => b.rights.giveRole({ ...give, seen })
		);
		expect(told(read.effect, p.id)).toMatchObject({ gains: { 'notebook.read': [d.id] }, manages: false });
		expect(read.effect!.programs[0]!.gains[0]!.people).toMatchObject([{ kind: Somebody_Kind.PROGRAM, name: 'Digest' }]);
		const after = await waiting;
		const [grant] = (await rightsIn(p.id)).grants;
		expect(after.audience).toBe(`${site}/programs/${p.id}`);
		expect(after.programs).toEqual({ [d.id]: { name: 'Digest', keys: [d.key], roles: [{ id: grant!.id, role: 'reader' }] } });
		// An older kit gets what it got (US6.2).
		const old = (await (await p.ask('bundle', { reads: '2' })).json()) as Bundle;
		expect('programs' in old || 'audience' in old).toBe(false);
		expect(old.people).toEqual({});

		// It has what was given to it, and neither more nor what everybody has.
		const { programs } = await b.rights.getHolderRights({ who: itself(d.id).who });
		expect(programs.map((r) => [r.programId, r.roles.map((r) => r.title), r.actions.map((a) => a.name)])).toEqual([[p.id, ['Reader'], ['notebook.read']]]);
		const ask = async (action: string) => {
			const why = await b.rights.whyNot({ programId: p.id, askingProgramId: d.id, action });
			return [why.yes, ...why.facts.map((f) => `${Fact_Step[f.step]} ${f.ok}`)];
		};
		expect(await ask('notebook.read')).toEqual([true, 'FRESH true', 'KNOWN true', 'LET_IN true', 'HAS true']);
		expect(await ask('page.edit')).toContain('HAS false');

		// The other one says when it was used (US5.3).
		expect(grant!.usedAt).toBeUndefined();
		await p.ask('bundle', { reads: '3', programs_used: `${d.id} nobody` });
		expect((await rightsIn(p.id)).grants[0]!.usedAt).toBeDefined();
	});

	it('goes on with a new key, and ends with the role (US3)', async () => {
		const [p, d] = [await fieldNotes(), await digest()];
		let now = (await (await p.ask('bundle', { reads: '3' })).json()) as Bundle;
		await b.rights.giveRole({ programId: p.id, role: 'editor', holder: itself(d.id) });
		now = await p.hears(now, (b) => d.id in b.programs!, '3');

		const anew = await digest(d.id);
		expect(anew.id).toBe(d.id);
		now = await p.hears(now, (b) => JSON.stringify(b.programs![d.id]?.keys) === JSON.stringify([anew.key]), '3');
		expect(now.programs![d.id]!.roles).toMatchObject([{ role: 'editor' }]);

		const [grant] = (await rightsIn(p.id)).grants;
		await b.rights.takeRole({ grantId: grant!.id });
		now = await p.hears(now, (b) => !(d.id in b.programs!), '3');
		await b.rights.giveRole({ programId: p.id, role: 'editor', holder: itself(d.id) });
		now = await p.hears(now, (b) => d.id in b.programs!, '3');
		await b.program.removeProgram({ id: d.id });
		now = await p.hears(now, (b) => !(d.id in b.programs!), '3');
		expect((await rightsIn(p.id)).grants).toEqual([]);
	});
});
