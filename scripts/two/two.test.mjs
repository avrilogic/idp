// Two instances from end to end (specs/013-instances): node --test scripts/two
// Each test has a world of its own, and they run beside each other.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { request } from 'node:https';
import { join } from 'node:path';
import { describe, it } from 'node:test';
import { PGBIN, World, sleep, until } from './world.mjs';

/** Seconds that `what` takes. */
async function timed(what) {
	const began = Date.now();
	await what();
	return (Date.now() - began) / 1000;
}

const test = (name, options, body) =>
	it(name, { timeout: 170_000 }, async (t) => {
		const w = await World.make(options);
		let failed = true;
		try {
			await body(w, t);
			failed = false;
		} finally {
			await w.end(failed);
		}
	});

describe('two instances', { concurrency: true }, () => {
	test('hand over under load, there and back (US1)', {}, async (w, t) => {
		const [a, b] = w.machines;
		await w.begin();
		assert.match(await b.refused('account', 'create', '--host', 'id.test', '--email', 'x@example.test', '--name', 'X'), /instance 1 writes/);
		assert.match(await b.refused('instance', 'hand-over'), /instance 1 writes/);
		assert.match(await b.refused('instance', 'take-over', '--the-other-is-off', '--yes'), /answers and works/);
		await assert.rejects(b.sql("UPDATE installation SET writer = 2"), /read-only/);

		for (const [from, to] of [[a, b], [b, a]]) {
			const load = w.load();
			await sleep(500);
			t.diagnostic(await from.idp('instance', 'hand-over'));
			await sleep(500);
			await load.stop();
			await w.nothingLost(to);
			assert.equal(await from.open(), false);
			assert.match(await from.status(), /follow\.sh/);
			// Commands, too, only where it writes.
			assert.match(await from.refused('account', 'suspend', '--host', 'id.test', '--email', 'ada@example.test'), new RegExp(`instance ${to.n} writes`));
			await until('the new writer has a backup of its own', 10, () => readdirSync(join(to.dir, 'backup')).some((f) => f.startsWith('backup-')));
			await from.follow();
			await w.settled(to, from);
		}
		const log = await a.sql("SELECT set_config('idp.tenant', (SELECT id::text FROM tenants), false); SELECT string_agg(action || ' ' || object, ',' ORDER BY number) FROM audit WHERE action LIKE 'instance.%'");
		assert.match(log, /instance\.alone instance:1,.*instance\.hand_over instance:2,.*instance\.hand_over instance:1/s);
		assert.equal(w.both, 0, 'both answered at once');
	});

	test('the machine of the writer is gone (US5)', {}, async (w, t) => {
		const [a, b] = w.machines;
		await w.begin();
		const load = w.load();
		await sleep(1000);
		await a.crash();
		const told = w.told;
		t.diagnostic(`took over after ${await timed(() => until('instance 2 took over', 60, () => b.open()))} s`);
		await until('changes go on', 10, () => w.told > told);
		await load.stop();
		await w.nothingLost(b);

		// It comes back with its old data, and answers nobody.
		await a.startDb();
		a.start();
		await until('it says that it is old', 15, async () => /another way/.test(await a.status()));
		assert.equal(await a.open(), false);
		assert.equal(await a.short(), 'closed writes');
		await a.idp('backup', 'now', '--of-old-data');
		await a.follow();
		await w.settled(b, a);

		// The other one again, a moment later: that is for a person.
		await b.crash();
		await until('the witness refuses', 60, async () => /now a person has to look/.test(await a.status()));
		assert.equal(await a.open(), false);
		assert.match(await a.idp('instance', 'take-over', '--the-other-is-off', '--yes'), /writes now, alone/);
		await until('instance 1 took over', 15, () => a.open());
		await w.nothingLost(a);
		assert.equal(w.both, 0, 'both answered at once');
	});

	test('an old snapshot of the writer is started', {}, async (w) => {
		const [a, b] = w.machines;
		await w.begin();
		await a.crash();
		const old = `${a.data}.old`;
		execFileSync('cp', ['-a', a.data, old]);
		await a.startDb();
		a.start();
		await w.settled(a, b);
		for (let i = 0; i < 20; i++) assert.ok(await w.change());
		await a.crash();
		rmSync(a.data, { recursive: true });
		renameSync(old, a.data);
		await a.startDb();
		// What the copy says first arrives while it still looks at its own database. So it cannot know yet whether
		// the copy has more, and must neither open nor tell the witness that it goes on alone.
		const unlock = await a.lock('installation');
		a.start();
		await until('it looks at its database', 15, () => a.waits());
		await sleep(500);
		unlock();
		// Its number is the right one, and the witness agrees. The copy does not.
		await until('it says that it is old', 15, async () => /an old state of the machine/.test(await a.status()));
		assert.equal(await a.open(), false);
		await until('instance 2 took over', 60, () => b.open());
		await w.nothingLost(b);
		await until('it says who writes', 15, async () => /instance 2 writes/.test(await a.status()));
		assert.equal(await a.open(), false);
		assert.equal(w.both, 0, 'both answered at once');
	});

	test('the writer loses the other one and the witness (US4)', {}, async (w, t) => {
		const [a, b] = w.machines;
		await w.begin();
		const load = w.load();
		await sleep(1000);
		const lines = [...w.cables.peer, ...w.cables.db, w.cables.witness[0]];
		for (const line of lines) line.cut();
		const closed = await timed(() => until('it closes', 20, async () => !(await a.open())));
		t.diagnostic(`closed after ${closed} s`);
		assert.ok(closed < 14, `${closed} s`);
		t.diagnostic(`and the other one opened after ${await timed(() => until('instance 2 took over', 40, () => b.open()))} s more`);
		await sleep(1000);
		await load.stop();
		await w.nothingLost(b);
		for (const line of lines) line.mend();
		await until('it says that it is old', 15, async () => /another way/.test(await a.status()));
		assert.equal(await a.open(), false);
		assert.equal(w.both, 0, 'both answered at once');
	});

	test('the machine of the writer stands still and goes on', {}, async (w) => {
		const [a, b] = w.machines;
		await w.begin();
		const load = w.load();
		await sleep(1000);
		a.pause(true);
		await until('instance 2 took over', 60, () => b.open());
		await sleep(1000);
		const before = w.told;
		a.pause(false);
		await until('it closes', 15, async () => !(await a.open()));
		await until('it says that it is old', 15, async () => /another way/.test(await a.status()));
		await load.stop();
		assert.ok(w.told >= before);
		await w.nothingLost(b);
	});

	test('the copy is gone for a while (US2)', {}, async (w, t) => {
		const [a, b] = w.machines;
		await w.begin();
		await b.crash();
		const load = w.load();
		const told = w.told;
		t.diagnostic(`changes went on after ${await timed(() => until('changes go on', 20, () => w.told > told + 5))} s`);
		await until('it says since when it is alone', 10, async () => /alone since/.test(await a.status()));
		assert.match(await a.status(), /witness\n.*alone/);
		await b.startDb();
		b.start();
		await w.settled(a, b);
		await load.stop();
		await w.nothingLost(b);

		// It is known again, so the copy may take over again.
		await a.crash();
		await until('instance 2 took over', 60, () => b.open());
		await w.nothingLost(b);
		assert.equal(w.both, 0, 'both answered at once');
	});

	test('nobody opens at a start without having asked', {}, async (w) => {
		const [a, b] = w.machines;
		await w.begin();
		await a.stop();
		await b.stop();
		w.witness.kill('SIGKILL');
		a.start();
		await until('it says that nobody answers', 15, async () => /neither instance 2 nor a witness/.test(await a.status()));
		await sleep(3000);
		assert.equal(await a.open(), false);
		// The witness alone is enough, also one that was started again.
		w.runWitness();
		await until('it opens', 15, () => a.open());
		b.start();
		await w.settled(a, b);
	});

	test('without a witness a person decides (US3)', { witness: false }, async (w) => {
		const [a, b] = w.machines;
		await w.begin();
		for (let i = 0; i < 20; i++) assert.ok(await w.change());
		await a.crash();
		await sleep(25_000);
		assert.equal(await b.open(), false, 'never by itself');
		assert.match(await b.refused('instance', 'take-over'), /--the-other-is-off/);
		const epoch = Number(await b.sql('SELECT epoch FROM installation'));
		assert.match(await b.idp('instance', 'take-over', '--the-other-is-off', '--yes'), /copied anew/);
		await until('instance 2 writes', 15, () => b.open());
		await w.nothingLost(b);
		assert.ok(Number(await b.sql('SELECT epoch FROM installation')) > epoch, 'a new epoch');
		// Its word holds at the next start, although nobody answers.
		await b.stop();
		b.start();
		await until('it opens again', 15, () => b.open());
		await a.startDb();
		a.start();
		await until('the old one stays closed', 15, async () => /another way/.test(await a.status()));
		await a.follow();
		await w.settled(b, a);

		// One again.
		await b.idp('instance', 'single');
		await b.stop();
		b.single = true;
		b.start();
		await until('it runs as one', 15, () => b.open());
		assert.equal(w.both, 0, 'both answered at once');
	});

	test('nobody else is the other one, and no key is missing', { witness: false }, async (w) => {
		const [a, b] = w.machines;
		await w.begin();
		// Another key at the database and at the port between them (T54).
		const stranger = join(w.dir, 'stranger');
		mkdirSync(stranger);
		const pem = join(stranger, 'instance.pem');
		writeFileSync(pem, await a.idp('instance', 'new-key'), { mode: 0o600 });
		const copy = (cert) =>
			execFileSync(join(PGBIN, 'psql'), [
				`host=127.0.0.1 port=${a.ports.db} user=copy replication=1 sslmode=require sslcert=${cert} sslkey=${cert}`,
				'-c',
				'IDENTIFY_SYSTEM'
			], { stdio: 'pipe' });
		assert.throws(() => copy(pem), /certificate|SSL|alert/i);
		copyFileSync(join(b.secrets, 'instance.pem'), join(stranger, 'right.pem'));
		execFileSync('chmod', ['600', join(stranger, 'right.pem')]);
		copy(join(stranger, 'right.pem'));
		const state = (cert) =>
			new Promise((done) => {
				const both = readFileSync(cert);
				const req = request({ host: '127.0.0.1', port: a.ports.peer, path: '/state', key: both, cert: both, rejectUnauthorized: false }, (res) => {
					res.resume();
					done(res.statusCode);
				});
				req.on('error', () => done('refused'));
				req.end();
			});
		assert.equal(await state(pem), 'refused');
		assert.equal(await state(join(b.secrets, 'instance.pem')), 200);
		assert.match(a.log, /unknown key/);

		// A new sealing key has to be at both first (FR-1312), and a copy without
		// a key that is in use cannot take over (FR-1304).
		const old = readFileSync(join(w.dir, 'sealing.keys'), 'utf8').trim();
		const line = await a.idp('seal', 'new-key');
		const both = join(w.dir, 'both.keys');
		writeFileSync(both, `${line}\n${old}\n`);
		a.keys = both;
		assert.match(await a.refused('seal', 'rotate'), /does not have the key/);
		const other = join(w.dir, 'other.keys');
		writeFileSync(other, `${await a.idp('seal', 'new-key')}\n`);
		await b.stop();
		b.keys = other;
		b.start();
		await until('it says what is missing', 30, async () => /could not take over/.test(await b.status()));
		assert.match(await a.refused('instance', 'hand-over'), /could not take over/);
		assert.equal(await a.open(), true);
		await a.crash();
		await until('instance 1 is gone', 15, async () => (await b.short()).endsWith('silent'));
		assert.match(await b.refused('instance', 'take-over', '--the-other-is-off', '--yes'), /could not work with the data/);
		b.keys = both;
		await b.stop();
		b.start();
		await until('it has the key again', 15, async () => !/could not take over/.test(await b.status()));
		await b.idp('instance', 'take-over', '--the-other-is-off', '--yes');
		await until('instance 2 writes', 15, () => b.open());
	});
});
