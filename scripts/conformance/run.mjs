// Lets the conformance suite of the OpenID Foundation test idp, and plays the
// person at the browser. Needs Docker Desktop, openssl and the built backend:
//
//   docker compose up -d db
//   node scripts/conformance/run.mjs [--keep] [module …]
//
// The first run loads about 0.8 GB. At the end everything is removed again;
// --keep leaves the suite there for the next run. A module is the end of a
// test's name, e.g. prompt-login. What each test wants: docu/conformance.md.
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer as createPlain, request as plain } from 'node:http';
import { createServer, request } from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));
const keep = process.argv.includes('--keep');
const only = process.argv.slice(2).filter((a) => a !== '--keep');

const SUITE = 'https://localhost.emobix.co.uk:8443';
const HOST = 'host.docker.internal:8863'; // how the suite's container reaches this machine
const IDP = `https://${HOST}`;
const EMAIL = 'ada@example.test';
/** Hands the sign-outs of idp to the suite, whose certificate idp has no reason to trust. */
const HEARS = 'http://127.0.0.1:8864';

const BASIC = ['oidcc-basic-certification-test-plan', { server_metadata: 'discovery', client_registration: 'static_client' }];
const LOGOUT = ['oidcc-rp-initiated-logout-certification-test-plan', { response_type: 'code', client_registration: 'static_client' }];
/** Each with programs of its own, so that they can run at the same time. */
const PLANS = {
	config: ['oidcc-config-certification-test-plan', {}],
	basic: BASIC,
	'basic-rs256': BASIC,
	logout: LOGOUT,
	'logout-rs256': LOGOUT,
	backchannel: ['oidcc-backchannel-rp-initiated-logout-certification-test-plan', { response_type: 'code', client_registration: 'static_client' }]
};

/** Warnings we live with. Anything else is something new. */
const KNOWN = {
	'oidcc-userinfo-post-body': 'UserInfoEndpointWithAccessTokenInBodyNotSupported',
	'oidcc-scope-profile': 'VerifyScopesReturnedInUserInfoClaims',
	'oidcc-scope-email': 'EnsureIdTokenDoesNotContainEmailForScopeEmail',
	'oidcc-alternate-happy-flow': 'EnsureIdTokenDoesNotContainEmailForScopeEmail',
	'oidcc-claims-essential': 'EnsureUserInfoContainsName'
};

/** Where the suite wants a person to look at a page, and which one it has to be. */
const PAGES = {
	'oidcc-prompt-login': '/signin callback /signin callback',
	'oidcc-max-age-1': '/signin callback /signin callback',
	'oidcc-ensure-registered-redirect-uri': '/problem?reason=redirect-address',
	'oidcc-ensure-request-object-with-redirect-uri': '/problem?reason=redirect-address',
	'oidcc-rp-initiated-logout-bad-post-logout-redirect-uri': '/signin callback /signout?done=yes&back=no',
	'oidcc-rp-initiated-logout-query-added-to-post-logout-redirect-uri': '/signin callback /signout?done=yes&back=no',
	'oidcc-rp-initiated-logout-modified-id-token-hint': '/signin callback /signout /signout?done=yes&back=no',
	'oidcc-rp-initiated-logout-no-id-token-hint': '/signin callback /signout /signout?done=yes&back=no',
	'oidcc-rp-initiated-logout-bad-id-token-hint': '/signin callback /signout /signout?done=yes&back=no',
	'oidcc-rp-initiated-logout-no-params': '/signin callback /signout /signout?done=yes',
	'oidcc-rp-initiated-logout-only-state': '/signin callback /signout /signout?done=yes',
	'oidcc-rp-initiated-logout-no-post-logout-redirect-uri': '/signin callback /signout?done=yes'
};

const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const docker = (...args) => execFileSync('docker', ['compose', ...args], { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
const suite = (...args) => docker('-f', 'scripts/conformance/compose.yml', ...args);
const sql = (text) => docker('exec', '-T', 'db', 'psql', '-U', 'postgres', '-qc', text);

/** Asks the suite or idp, both on this machine with certificates of their own. */
function send(address, { method = 'GET', headers = {}, body } = {}) {
	const url = new URL(address);
	if (![IDP, SUITE].includes(url.origin)) throw new Error(`neither idp nor the suite: ${url}`);
	return new Promise((done, failed) => {
		const { port, pathname, search, host } = url;
		const length = body === undefined ? {} : { 'Content-Length': Buffer.byteLength(body) };
		const options = { host: '127.0.0.1', port, path: pathname + search, method, headers: { Host: host, ...headers, ...length }, rejectUnauthorized: false };
		const req = request(options, async (res) => done({ status: res.statusCode, headers: res.headers, text: Buffer.concat(await res.toArray()).toString() }));
		req.on('error', failed).end(body);
	});
}

async function api(method, path, body) {
	const type = typeof body === 'string' ? 'text/plain' : 'application/json';
	const text = body === undefined || typeof body === 'string' ? body : JSON.stringify(body);
	const res = await send(`${SUITE}/api/${path}`, { method, headers: { 'Content-Type': type }, body: text });
	if (res.status >= 300) throw new Error(`${method} ${path}: ${res.status} ${res.text.slice(0, 300)}`);
	return res.text ? JSON.parse(res.text) : undefined;
}

/** The person: signs in and says yes. `seen` are the pages they came to. */
class Person {
	seen = [];
	#cookies = new Map();
	constructor(password) {
		this.password = password;
	}

	async #ask(url, init = {}) {
		const ours = url.startsWith(IDP);
		const cookie = [...this.#cookies].map((c) => c.join('=')).join('; ');
		const headers = { 'User-Agent': 'Browser', ...(ours && cookie && !init.strange && { Cookie: cookie }), ...init.headers };
		const res = await send(url, { ...init, headers });
		for (const set of (ours && res.headers['set-cookie']) || []) {
			const [, name, value] = set.match(/^([^=]+)=([^;]*)/);
			if (value) this.#cookies.set(name, value);
			else this.#cookies.delete(name);
		}
		return res;
	}

	#post(url, type, body, from = IDP) {
		const site = from === IDP ? 'same-origin' : 'cross-site';
		const headers = { 'Content-Type': type, Origin: from, 'Sec-Fetch-Site': site };
		return this.#ask(url, { method: 'POST', headers, body, strange: from !== IDP });
	}

	async #call(name, message) {
		const res = await this.#post(`${IDP}/idp.v1.SignInService/${name}`, 'application/json', JSON.stringify(message));
		if (res.status !== 200) throw new Error(`${name}: ${res.status} ${res.text}`);
		return JSON.parse(res.text);
	}

	#form = (url, fields, from) => this.#post(url, 'application/x-www-form-urlencoded', new URLSearchParams(fields).toString(), from);

	async open(address, method) {
		let url = new URL(address);
		const strange = { headers: { 'Sec-Fetch-Site': 'cross-site' } };
		let res = method === 'POST' ? await this.#form(url.origin + url.pathname, url.searchParams, SUITE) : await this.#ask(url.href, strange);
		for (let i = 0; i < 12; i++) {
			const { pathname, searchParams } = url;
			if (res.headers.location) {
				url = new URL(res.headers.location, url);
				res = await this.#ask(url.href);
			} else if (url.origin === SUITE) {
				// Its page reports what stands behind the # of the address: nothing.
				const report = res.text.match(/open\('POST', ("[^"]+")/);
				if (report) await send(JSON.parse(report[1]), { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: '' });
				return void this.seen.push(report ? 'callback' : pathname);
			} else if (pathname === '/signin') {
				this.seen.push(pathname);
				const { attempt } = await this.#call('BeginAttempt', {});
				await this.#call('TryPassword', { attempt, email: EMAIL, password: this.password });
				url = new URL(searchParams.get('next'), IDP);
				res = await this.#ask(url.href);
			} else if (pathname === '/signout' && !searchParams.has('done')) {
				this.seen.push(pathname);
				url = new URL('/oauth/logout', IDP);
				res = await this.#form(url.href, [...searchParams, ['confirm', 'yes']]);
			} else {
				return void this.seen.push(pathname + url.search);
			}
		}
		throw new Error(`sent around in circles: ${url}`);
	}
}

const PICTURE = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

/** Runs one test. Returns its result, the pages, and what we did not expect. */
async function test(plan, { testModule: name, variant }, password) {
	const { id } = await api('POST', `runner?${new URLSearchParams({ test: name, plan, variant: JSON.stringify(variant ?? {}) })}`);
	const person = new Person(password);
	let info;
	for (const end = Date.now() + 60_000; ; await pause(200)) {
		info = await api('GET', `info/${id}`);
		if (['FINISHED', 'INTERRUPTED'].includes(info.status) || Date.now() > end) break;
		if (info.status !== 'WAITING') continue;
		// It may have gone on in the meantime.
		const { browser } = await api('GET', `runner/${id}`).catch(() => ({}));
		const [next] = browser?.urlsWithMethod ?? [];
		if (next) {
			await api('POST', `runner/browser/${id}/visit?${new URLSearchParams({ url: next.url })}`);
			await person.open(next.url, next.method);
		} else if (browser?.uploadsRequired && person.seen.length) {
			// It wants a picture of the page. We compare the address instead (PAGES).
			const wanted = (await api('GET', `log/${id}`)).filter((e) => e.upload);
			for (const { upload } of wanted) await api('POST', `log/${id}/images/${upload}`, PICTURE);
		}
	}
	const log = await api('GET', `log/${id}`);
	const pages = person.seen.join(' ');
	const news = log.filter((e) => e.result === 'FAILURE' || e.exceptionClass || (e.result === 'WARNING' && e.src !== KNOWN[name]));
	const trouble = news.map((e) => `${e.result ?? 'ERROR'} ${e.src}: ${e.msg ?? e.error}`);
	if (info.status !== 'FINISHED') trouble.push(`the test is ${info.status}`);
	if (info.result === 'REVIEW' && pages !== PAGES[name]) trouble.push(`expected the pages ${PAGES[name]}`);
	return { result: info.result ?? info.status, pages, trouble };
}

/** idp with a database, a tenant and an account of its own, behind TLS. */
async function start(dir) {
	const bin = process.env.IDP_BIN ?? join(root, 'backend/target/debug/idp');
	const env = {
		...process.env,
		IDP_DATABASE_URL: 'postgres://idp:idp@127.0.0.1:5440/idp_conformance?sslmode=disable',
		IDP_SEALING_KEY_FILE: join(dir, 'keys'),
		IDP_ADDR: '127.0.0.1:8861',
		IDP_TRUST_PROXY: 'true',
		RUST_LOG: 'warn'
	};
	const idp = (words, ...flags) => execFileSync(bin, [...words.split(' '), '--host', HOST, ...flags], { env, encoding: 'utf8' });
	writeFileSync(env.IDP_SEALING_KEY_FILE, `conformance ${randomBytes(32).toString('base64')}`);
	const [key, cert] = [join(dir, 'key.pem'), join(dir, 'cert.pem')];
	const self = ['-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-keyout', key, '-out', cert];
	execFileSync('openssl', ['req', ...self, '-subj', '/CN=host.docker.internal', '-addext', 'subjectAltName=DNS:host.docker.internal'], { stdio: 'ignore' });

	idp('tenant create', '--name', 'Suite');
	const said = idp('account create', '--email', EMAIL, '--name', 'Ada Example');
	const password = said.match(/password[^:]*: (\S+)/i)[1];
	const programs = Object.fromEntries(
		Object.keys(PLANS).map((plan) => {
			const at = `${SUITE}/test/a/idp-${plan}`;
			const addresses = ['--redirect', `${at}/callback`, '--redirect', `${at}/callback?dummy1=lorem&dummy2=ipsum`, '--after-logout', `${at}/post_logout_redirect`];
			// The suite tests OpenID Connect of 2014, without PKCE.
			const flags = ['--everybody', '--no-pkce', ...(plan.endsWith('rs256') ? ['--rs256'] : [])];
			if (plan === 'backchannel') flags.push('--backchannel-logout', `${HEARS}/test/a/idp-${plan}/backchannel_logout`);
			const three = [1, 2, 3].map((n) => {
				const id = `${plan}-${n}`;
				const said = idp('client create', '--id', id, '--name', 'Suite', ...addresses, ...flags);
				return { client_id: id, client_secret: said.match(/secret \(shown once\): (\S+)/)[1] };
			});
			return [plan, three];
		})
	);

	const service = spawn(bin, ['serve'], { env, stdio: 'inherit' });
	const proxy = createServer({ key: readFileSync(key), cert: readFileSync(cert) }, (req, res) => {
		const headers = { ...req.headers, 'x-forwarded-for': '10.0.0.1' };
		const on = plain({ host: '127.0.0.1', port: 8861, path: req.url, method: req.method, headers }, (answer) => {
			res.writeHead(answer.statusCode, answer.headers);
			answer.pipe(res);
		});
		on.on('error', () => res.writeHead(502).end());
		req.pipe(on);
	});
	proxy.listen(8863, '127.0.0.1');
	const hears = createPlain(async (req, res) => {
		const body = Buffer.concat(await req.toArray()).toString();
		const headers = { 'Content-Type': req.headers['content-type'] };
		const answer = await send(SUITE + req.url, { method: 'POST', headers, body }).catch(() => ({ status: 502 }));
		res.writeHead(answer.status).end();
	});
	hears.listen(8864, '127.0.0.1');
	const stop = async () => {
		hears.close();
		hears.closeAllConnections();
		proxy.close();
		proxy.closeAllConnections();
		if (service.exitCode === null) await new Promise((done) => service.once('exit', done) && service.kill());
	};
	return { password, programs, stop };
}

async function up(address, seconds) {
	for (let i = 0; i < seconds; i++, await pause(1000)) {
		if ((await send(address).catch(() => undefined))?.status === 200) return;
	}
	throw new Error(`no answer from ${address}`);
}

const dir = mkdtempSync(join(tmpdir(), 'idp-conformance-'));
let idp;
try {
	suite('up', '-d', '--quiet-pull');
	sql('DROP DATABASE IF EXISTS idp_conformance WITH (FORCE)');
	sql('CREATE DATABASE idp_conformance OWNER idp');
	idp = await start(dir);
	await Promise.all([up(`${IDP}/readyz`, 20), up(`${SUITE}/api/plan?length=1`, 90)]);

	const runs = Object.entries(PLANS).map(async ([key, [name, variant]]) => {
		const [client, client2, client_secret_post] = idp.programs[key];
		const server = { discoveryUrl: `${IDP}/.well-known/openid-configuration`, login_hint: EMAIL };
		const config = { alias: `idp-${key}`, description: key, server, client, client2, client_secret_post, consent: {}, browser: [] };
		const { id, modules } = await api('POST', `plan?${new URLSearchParams({ planName: name, variant: JSON.stringify(variant) })}`, config);
		const results = [];
		for (const module of modules) {
			if (only.length && !only.some((end) => module.testModule.endsWith(end))) continue;
			const did = await test(id, module, idp.password).catch((e) => ({ result: 'BROKEN', pages: '', trouble: [e.stack] }));
			console.log(`${key.padEnd(13)} ${did.result.padEnd(8)} ${module.testModule}  ${did.pages}`);
			for (const line of did.trouble) console.log(`   !! ${line}`);
			results.push(did);
		}
		return results;
	});
	const all = (await Promise.all(runs)).flat();
	const bad = all.filter((r) => r.trouble.length).length;
	console.log(`\n${all.length} tests, ${bad} with something new`);
	process.exitCode = bad || !all.length ? 1 : 0;
} finally {
	await idp?.stop();
	sql('DROP DATABASE IF EXISTS idp_conformance WITH (FORCE)');
	if (!keep) suite('down', '--volumes', '--rmi', 'all');
	rmSync(dir, { recursive: true });
}
