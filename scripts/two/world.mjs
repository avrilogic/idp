// Two instances of idp with a PostgreSQL each, a witness, and cables that can
// be cut. Real processes, real kills. Needs Linux, root (PostgreSQL runs as the
// user postgres) and PostgreSQL 19 in PGBIN; IDP_BIN is the built idp.
import { execFile, spawn, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { request } from 'node:http';
import { connect, createServer } from 'node:net';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);
export const PGBIN = process.env.PGBIN ?? '/usr/lib/postgresql/19/bin';
const IDP = resolve(process.env.IDP_BIN ?? 'backend/target/debug/idp');
const deploy = resolve(import.meta.dirname, '../../deploy');
const id = (what) => Number(spawnSync('id', [what, 'postgres'], { encoding: 'utf8' }).stdout);
const postgres = { uid: id('-u'), gid: id('-g') };
const HOST = 'id.test';

export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** Waits until `check` returns something true. */
export async function until(what, seconds, check) {
	const end = Date.now() + seconds * 1000;
	let last;
	for (;;) {
		try {
			last = await check();
			if (last) return last;
		} catch (err) {
			last = err;
		}
		if (Date.now() > end) throw new Error(`not within ${seconds} s: ${what} (${last?.message ?? last})`);
		await sleep(100);
	}
}

// Below those that the system hands out to whoever calls somebody.
let port = 20_000;
const free = () => port++;

/** A way to a port that can be cut: then nothing gets through any more. */
class Cable {
	open = true;
	ends = new Set();
	constructor(to) {
		this.server = createServer((from) => {
			// Like a cable that is out: silence, no refusal.
			if (!this.open) return void this.ends.add(from.on('error', () => {}));
			const on = connect(to, '127.0.0.1');
			for (const [a, b] of [
				[from, on],
				[on, from]
			]) {
				this.ends.add(a);
				a.pipe(b);
				a.on('error', () => b.destroy());
				a.on('close', () => {
					this.ends.delete(a);
					b.destroy();
				});
			}
		});
	}
	async lay() {
		this.port = await new Promise((done) => this.server.listen(0, '127.0.0.1', () => done(this.server.address().port)));
		return this;
	}
	cut() {
		this.open = false;
		for (const end of this.ends) end.unpipe(), end.pause();
	}
	mend() {
		for (const end of this.ends) end.destroy();
		this.ends.clear();
		this.open = true;
	}
}

class Machine {
	constructor(world, n, ports) {
		Object.assign(this, { world, n, ports, dir: join(world.dir, String(n)) });
		this.secrets = join(this.dir, 'secrets');
		this.data = join(this.dir, 'db', 'data');
		mkdirSync(this.secrets, { recursive: true });
		mkdirSync(join(this.dir, 'db'));
		mkdirSync(join(this.dir, 'backup'));
		this.log = '';
	}

	get other() {
		return this.world.machines[2 - this.n];
	}

	async prepare() {
		const { stdout } = await run(IDP, ['instance', 'new-key']);
		writeFileSync(join(this.secrets, 'instance.pem'), stdout);
	}

	/** What second.sh does. */
	arrange() {
		copyFileSync(join(this.other.secrets, 'instance.pem'), join(this.secrets, 'other.pem'));
		const hba = readFileSync(join(deploy, 'two/pg_hba.conf'), 'utf8');
		writeFileSync(join(this.secrets, 'pg_hba.conf'), hba.replace(/\bOTHER\b/g, '127.0.0.1/32'));
		spawnSync('chown', ['-R', 'postgres:postgres', this.dir]);
		spawnSync('chmod', ['755', this.dir]);
		spawnSync('sh', ['-c', `chmod 600 ${this.secrets}/*`]);
	}

	async initdb() {
		await run(join(PGBIN, 'initdb'), ['-D', this.data, '-U', 'postgres', '--auth=trust', '--no-sync'], postgres);
	}

	/** Starts PostgreSQL with the settings of compose.second.yml. */
	async startDb() {
		const compose = readFileSync(join(deploy, 'compose.second.yml'), 'utf8');
		const given = compose.match(/command:\n([\s\S]*?)volumes:/)[1];
		const settings = [...given.matchAll(/- (\w+=.*)/g)].map((m) =>
			m[1].replaceAll('/secrets/', this.secrets + '/').replace(/\$\{IDP_INSTANCE.*\}/, String(this.n))
		);
		// Only processes are killed here, and what they have written stays with the system. With fsync PostgreSQL
		// writes every file to the disk after a crash, before it starts: half a minute on a busy one.
		const more = [`port=${this.ports.db}`, 'listen_addresses=127.0.0.1', `unix_socket_directories=${this.dir}`, 'fsync=off'];
		const args = ['-D', this.data, ...[...settings, ...more].flatMap((s) => ['-c', s])];
		this.db = spawn(join(PGBIN, 'postgres'), args, { ...postgres, detached: true, stdio: ['ignore', 'pipe', 'pipe'] });
		this.db.stderr.on('data', (d) => (this.log += d));
		await until(`database ${this.n} answers`, 60, () => this.sql('SELECT 1', 'postgres', 'postgres'));
	}

	killDb() {
		for (const pid of this.dbPids()) {
			try {
				process.kill(pid, 'SIGKILL');
			} catch {
				// It has ended by itself meanwhile.
			}
		}
		this.db = undefined;
		rmSync(join(this.data, 'postmaster.pid'), { force: true });
	}

	/** The server and all it has started. */
	dbPids() {
		const { pid } = this.db;
		const all = readFileSync(`/proc/${pid}/task/${pid}/children`, 'utf8');
		return [pid, ...all.split(' ').map(Number).filter(Boolean)];
	}

	async sql(sql, user = 'idp', db = 'idp') {
		const at = [`-h127.0.0.1`, `-p${this.ports.db}`, `-U${user}`, `-d${db}`];
		const { stdout } = await run(join(PGBIN, 'psql'), [...at, '-Atqc', sql], { timeout: 5000 });
		return stdout.trim();
	}

	/** Nobody reads this table until the function that comes back is called. */
	async lock(table) {
		const at = ['-h127.0.0.1', `-p${this.ports.db}`, '-Upostgres', '-didp', '-Atq'];
		const psql = spawn(join(PGBIN, 'psql'), at, { stdio: ['pipe', 'pipe', 'ignore'] });
		psql.stdin.write(`BEGIN; LOCK TABLE ${table}; SELECT 'locked';\n`);
		await new Promise((done) => psql.stdout.once('data', done));
		return () => psql.stdin.end();
	}

	/** Its idp waits for a table that is locked. */
	async waits() {
		const sql = "SELECT count(*) FROM pg_stat_activity WHERE application_name = 'idp instance' AND wait_event_type = 'Lock'";
		return (await this.sql(sql, 'postgres', 'postgres')) !== '0';
	}

	get env() {
		const { world, n } = this;
		const two = {
			IDP_INSTANCE: String(n),
			IDP_OTHER: `127.0.0.1:${world.cables.peer[n - 1].port}`,
			IDP_OTHER_CERT_FILE: join(this.secrets, 'other.pem'),
			IDP_INSTANCE_KEY_FILE: join(this.secrets, 'instance.pem'),
			IDP_PEER_ADDR: `127.0.0.1:${this.ports.peer}`
		};
		if (world.witnessed) {
			two.IDP_WITNESS = `127.0.0.1:${world.cables.witness[n - 1].port}`;
			two.IDP_WITNESS_CERT_FILE = join(world.dir, 'witness.crt');
		}
		return {
			...process.env,
			IDP_DATABASE_URL: `postgres://idp@127.0.0.1:${this.ports.db}/idp?sslmode=disable`,
			IDP_SEALING_KEY_FILE: this.keys ?? join(world.dir, 'sealing.keys'),
			IDP_ADDR: `127.0.0.1:${this.ports.http}`,
			IDP_BACKUP_DIR: join(this.dir, 'backup'),
			IDP_BACKUP_KEY: world.backupKey,
			IDP_PLAIN_HTTP: 'true',
			...(this.single ? {} : two)
		};
	}

	async idp(...words) {
		const { stdout } = await run(IDP, words, { env: this.env, timeout: 120_000 });
		return stdout.trim();
	}

	/** The same, for what has to be refused; returns what it says. */
	async refused(...words) {
		const done = await this.idp(...words).then(
			(text) => ({ text }),
			(err) => ({ err: String(err.stderr) })
		);
		if (!done.err) throw new Error(`idp ${words.join(' ')} was not refused: ${done.text}`);
		return done.err;
	}

	start() {
		this.service = spawn(IDP, ['serve'], { env: this.env, stdio: ['ignore', 'ignore', 'pipe'] });
		this.service.stderr.on('data', (d) => (this.log += d));
		const mine = this.service;
		mine.on('exit', () => this.service === mine && (this.service = undefined));
	}

	async stop(signal = 'SIGTERM') {
		const gone = this.service;
		if (!gone) return;
		const end = new Promise((done) => gone.on('exit', done));
		gone.kill(signal);
		await end;
	}

	/** Everything stands still, as a virtual machine that is paused. */
	pause(yes) {
		const signal = yes ? 'SIGSTOP' : 'SIGCONT';
		for (const pid of [this.service.pid, ...this.dbPids()]) process.kill(pid, signal);
	}

	/** The power goes. */
	async crash() {
		this.killDb();
		await this.stop('SIGKILL');
	}

	/** What follow.sh does with the database. */
	async follow() {
		await this.stop();
		if (this.db) this.killDb();
		await run('sh', [join(deploy, 'two/copy-database.sh'), '127.0.0.1', String(this.n), this.secrets], {
			...postgres,
			env: {
				PATH: `${PGBIN}:${process.env.PATH}`,
				PGDATA: this.data,
				IDP_OTHER_DB_PORT: String(this.world.cables.db[this.n - 1].port)
			}
		});
		await this.startDb();
		this.start();
	}

	status() {
		return this.idp('instance', 'status');
	}

	short() {
		return this.idp('instance', 'status', '--short');
	}

	/** One request of the public address; `undefined` if nobody is there. */
	ask(path, body, cookie, timeout = 1000) {
		return new Promise((done) => {
			const headers = { Host: HOST, 'Content-Type': 'application/json', ...(cookie && { Cookie: cookie }) };
			const method = body ? 'POST' : 'GET';
			const req = request({ host: '127.0.0.1', port: this.ports.http, path, method, headers, timeout }, (res) => {
				let text = '';
				res.on('data', (d) => (text += d));
				res.on('error', () => done(undefined));
				res.on('end', () => done({ status: res.statusCode, text, cookies: res.headers['set-cookie'] ?? [] }));
			});
			req.on('timeout', () => req.destroy());
			req.on('error', () => done(undefined));
			req.end(body && JSON.stringify(body));
		});
	}

	open() {
		return this.ask('/healthz').then((r) => r?.status === 200);
	}
}

export class World {
	told = 0;
	tried = 0;
	both = 0;
	ended = false;

	static async make({ witness = true } = {}) {
		const w = new World();
		w.dir = mkdtempSync('/tmp/two-');
		spawnSync('chmod', ['755', w.dir]);
		w.witnessed = witness;
		writeFileSync(join(w.dir, 'sealing.keys'), (await run(IDP, ['seal', 'new-key'])).stdout);
		const { stdout } = await run(IDP, ['backup', 'new-key']);
		w.backupKey = stdout.match(/^age1\w+$/m)[0];
		w.privateKey = stdout.match(/^AGE-SECRET-KEY-\S+$/m)[0];
		const ports = () => ({ http: free(), peer: free(), db: free() });
		w.machines = [];
		for (const n of [1, 2]) w.machines.push(new Machine(w, n, ports()));
		const [a, b] = w.machines;
		await Promise.all([a.prepare(), b.prepare()]);
		w.witnessPort = free();
		const lay = (to) => new Cable(to).lay();
		w.cables = {
			// Each from instance 1 and from instance 2.
			peer: [await lay(b.ports.peer), await lay(a.ports.peer)],
			db: [await lay(b.ports.db), await lay(a.ports.db)],
			witness: [await lay(w.witnessPort), await lay(w.witnessPort)]
		};
		a.arrange();
		b.arrange();
		if (witness) await w.startWitness();

		// Instance 1 runs, as one that is alone.
		await a.initdb();
		await a.startDb();
		await a.sql('CREATE ROLE idp LOGIN', 'postgres', 'postgres');
		await a.sql('CREATE DATABASE idp OWNER idp', 'postgres', 'postgres');
		const grants = join(deploy, 'two/grants.sql');
		const at = [`-h127.0.0.1`, `-p${a.ports.db}`, '-Upostgres', '-didp', '-vON_ERROR_STOP=1'];
		for (let i = 0; i < 2; i++) await run(join(PGBIN, 'psql'), [...at, '-qf', grants]);
		a.single = true;
		await a.idp('tenant', 'create', '--host', HOST, '--name', 'Test');
		const made = await a.idp('account', 'create', '--host', HOST, '--email', 'ada@example.test', '--name', 'Ada');
		w.password = made.split(': ').pop();
		a.single = false;
		return w;
	}

	/** Two that run and follow, with a session of Ada. */
	async begin() {
		const [a, b] = this.machines;
		a.start();
		await until('it says that nobody has said there are two', 15, async () => (await a.status()).includes('instance alone'));
		await a.idp('instance', 'alone');
		await until('instance 1 writes', 15, () => a.open());
		await b.follow();
		await this.settled(a, b);
		await this.signIn(a);
		this.watch();
	}

	/** `a` writes, `b` follows and has everything. */
	async settled(a, b) {
		await until(`instance ${a.n} writes and ${b.n} follows`, 40, async () => {
			const text = await a.status();
			return text.includes('a change counts when') && (await a.short()) === 'writes follows' && (await b.short()) === 'follows writes';
		});
		if (this.witnessed) await until('the witness knows', 10, async () => !(await a.status()).includes(', alone'));
	}

	async startWitness() {
		const pem = join(this.dir, 'witness.pem');
		const { stdout } = await run(IDP, ['instance', 'new-key']);
		writeFileSync(pem, stdout, { flag: 'a' });
		const own = readFileSync(pem, 'utf8');
		writeFileSync(join(this.dir, 'witness.crt'), own.slice(own.indexOf('-----BEGIN CERTIFICATE')));
		this.witnessEnv = {
			...process.env,
			IDP_INSTANCE_KEY_FILE: pem,
			IDP_FIRST_CERT_FILE: join(this.machines[0].secrets, 'instance.pem'),
			IDP_SECOND_CERT_FILE: join(this.machines[1].secrets, 'instance.pem'),
			IDP_WITNESS_FILE: join(this.dir, 'line.json'),
			IDP_PEER_ADDR: `127.0.0.1:${this.witnessPort}`
		};
		this.runWitness();
	}

	runWitness() {
		this.witness = spawn(IDP, ['witness'], { env: this.witnessEnv, stdio: ['ignore', 'ignore', 'pipe'] });
		this.witness.stderr.on('data', (d) => (this.witnessLog = (this.witnessLog ?? '') + d));
	}

	async signIn(at) {
		const cookies = (res) => res.cookies.map((c) => c.split(';')[0]).join('; ');
		const call = async (what, body, cookie) => {
			const res = await at.ask(`/idp.v1.SignInService/${what}`, body, cookie, 10_000);
			if (res?.status !== 200) throw new Error(`${what}: ${res?.status} ${res?.text}`);
			return res;
		};
		const begun = await call('BeginAttempt', {});
		const { attempt } = JSON.parse(begun.text);
		const who = { email: 'ada@example.test', password: this.password };
		const done = await call('TryPassword', { attempt, ...who }, cookies(begun));
		this.cookie = `${cookies(begun)}; ${cookies(done)}`;
	}

	/** Ada changes her name at whoever answers; says whether it was confirmed. */
	async change(timeout) {
		const name = `Ada ${++this.tried}`;
		for (const m of this.machines) {
			const res = await m.ask('/idp.v1.MeService/SetName', { name }, this.cookie, timeout);
			if (res?.status === 200) {
				this.told = this.tried;
				return m;
			}
		}
		return undefined;
	}

	/** Changes all the time until `stop` is called. */
	load() {
		let on = true;
		const work = (async () => {
			// A test that fails in between stops nothing, and node would never end.
			while (on && !this.ended) if (!(await this.change())) await sleep(50);
		})();
		return {
			stop: async () => {
				on = false;
				await work;
			}
		};
	}

	/** Nothing that somebody was told of is missing. */
	async nothingLost(at) {
		const name = await at.sql("SET idp.tenant = ''; SELECT 1").then(async () => {
			const t = await at.sql('SELECT id FROM tenants');
			return at.sql(`SELECT set_config('idp.tenant', '${t}', false); SELECT name FROM accounts`);
		});
		const number = Number(name.split(' ').pop());
		if (number < this.told) throw new Error(`change ${this.told} was confirmed, and ${number} is the last one there`);
	}

	/** Counts how often both answer at once. */
	watch() {
		this.watching = true;
		(async () => {
			while (this.watching) {
				const open = await Promise.all(this.machines.map((m) => m.open()));
				if (open.every(Boolean)) this.both++;
				await sleep(20);
			}
		})();
	}

	async end(failed) {
		this.watching = false;
		this.ended = true;
		if (failed) {
			for (const m of this.machines) console.log(`--- instance ${m.n}\n${m.log}`);
			console.log(`--- witness\n${this.witnessLog}`);
		}
		for (const m of this.machines) {
			m.service?.kill('SIGKILL');
			if (m.db) m.killDb();
		}
		this.witness?.kill('SIGKILL');
		for (const c of Object.values(this.cables).flat()) c.mend(), c.server.close();
		rmSync(this.dir, { recursive: true, force: true });
	}
}
