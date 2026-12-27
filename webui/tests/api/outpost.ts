// An outpost as a process of its own, and the reverse proxies in front of it: each
// asks with the headers that it sends (specs/005-outposts/contracts/http.md).
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer, request, type IncomingHttpHeaders } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { inject, onTestFinished } from 'vitest';
import type { Browser } from './client.js';
import { listen } from './port.js';

interface Answer {
	status: number;
	headers: IncomingHttpHeaders;
	text: string;
}
type Sent = Record<string, string>;

/** Not `fetch`: that writes headers of its own, which count here. */
function ask(port: number, method: string, path: string, headers: Sent): Promise<Answer> {
	return new Promise((done, fail) => {
		const req = request({ host: '127.0.0.1', port, method, path, headers }, async (res) => {
			let text = '';
			for await (const part of res) text += part;
			done({ status: res.statusCode!, headers: res.headers, text });
		});
		req.on('error', fail);
		req.end();
	});
}

/** An outpost with a file of its own. `line` joins it. */
export async function outpost(line: string) {
	const dir = mkdtempSync(join(tmpdir(), 'idp-outpost-'));
	const server = createServer();
	const port = await listen(server);
	await new Promise((done) => server.close(done));
	const { bin, args } = inject('backend');
	const file = join(dir, 'outpost.json');
	let running: ChildProcess | undefined;
	let said = '';

	async function stop() {
		const ends = new Promise((done) => running?.once('exit', done));
		if (running?.kill()) await ends;
		running = undefined;
	}
	async function start(env: Sent = {}) {
		const own = { IDP_OUTPOST_FILE: file, IDP_OUTPOST_ADDR: `127.0.0.1:${port}`, ...env };
		running = spawn(bin, [...args, 'outpost'], { env: { ...process.env, ...own }, stdio: ['ignore', 'pipe', 'pipe'] });
		for (const out of [running.stdout!, running.stderr!]) out.on('data', (part) => (said += part));
		await until(() => ask(port, 'GET', '/healthz', {}).then((a) => a.status === 200, () => false), () => `the outpost is not there: ${said}`);
	}
	onTestFinished(async () => {
		await stop();
		rmSync(dir, { recursive: true });
	});
	await start({ IDP_OUTPOST_LINE: line });
	return { port, start, stop, log: () => said, kept: () => readFileSync(file, 'utf8') };
}

/** Waits until it is so; ten seconds at most. */
export async function until(is: () => Promise<boolean>, why: () => string) {
	for (let i = 0; i < 100; i++) {
		if (await is()) return;
		await new Promise((done) => setTimeout(done, 100));
	}
	throw new Error(why());
}

export type Kind = 'nginx' | 'caddy' | 'traefik';

/** What the proxy asks about a request, and what the browser gets if it is a no. */
async function decide(kind: Kind, port: number, method: string, url: URL, sent: Sent): Promise<Answer> {
	const [host, uri, scheme] = [url.host, url.pathname + url.search, url.protocol.slice(0, -1)];
	if (kind === 'nginx') {
		const own = { host: `127.0.0.1:${port}`, 'x-original-url': `${scheme}://${host}${uri}`, 'x-original-method': method };
		const answer = await ask(port, 'GET', '/auth/nginx', { ...sent, ...own });
		const to = answer.headers['x-idp-location'];
		// `error_page 401 = @idp`, which sends on whoever has an address.
		return answer.status === 401 && to ? { status: 302, headers: { location: String(to) }, text: '' } : answer;
	}
	const own = { 'x-forwarded-proto': scheme, 'x-forwarded-host': host, 'x-forwarded-uri': uri, 'x-forwarded-method': method, 'x-forwarded-for': '10.0.0.9' };
	const more: Sent = kind === 'caddy' ? { host } : { host: `127.0.0.1:${port}`, 'x-forwarded-port': '443' };
	return ask(port, 'GET', '/auth/forward', { ...sent, ...own, ...more });
}

/** What the docs tell each proxy to take over from a yes; it also takes away what came under these names. */
const TAKEN = ['x-idp-id', 'x-idp-user', 'x-idp-name', 'x-idp-email', 'x-idp-groups', 'x-idp-assertion', 'remote-user'];

/** A browser that also opens hosts behind a proxy with an outpost. */
export class Visitor {
	/** Cookies by origin. */
	jars = new Map<string, Map<string, string>>();
	/** What came with the last answer of a host. */
	setCookies: string[] = [];

	constructor(
		readonly at: Browser,
		readonly kind: Kind,
		readonly port: number
	) {}

	/** One request to a host. A 200 of the app says which headers it got. */
	async send(address: string | URL, method = 'GET', headers: Sent = { 'sec-fetch-mode': 'navigate' }): Promise<Answer> {
		const url = new URL(address);
		const jar = this.jars.get(url.origin) ?? new Map<string, string>();
		this.jars.set(url.origin, jar);
		const sent: Sent = { host: url.host, ...headers };
		if (jar.size) sent.cookie = [...jar].map(([k, v]) => `${k}=${v}`).join('; ');
		let answer: Answer;
		if (url.pathname.startsWith('/.idp/')) {
			const own = { 'x-forwarded-proto': url.protocol.slice(0, -1), 'x-forwarded-host': url.host };
			answer = await ask(this.port, method, url.pathname + url.search, { ...sent, ...own });
		} else {
			answer = await decide(this.kind, this.port, method, url, sent);
			if (answer.status === 200) {
				const taken = TAKEN.map((name) => [name, answer.headers[name]]);
				answer = { status: 200, headers: {}, text: JSON.stringify({ ...sent, ...Object.fromEntries(taken) }) };
			}
		}
		this.setCookies = answer.headers['set-cookie'] ?? [];
		for (const set of this.setCookies) {
			const [name = '', value = ''] = set.split(';')[0]!.split('=');
			if (value) jar.set(name, value);
			else jar.delete(name);
		}
		return answer;
	}

	/** Opens an address and goes where it is sent, up to a page. */
	async open(address: string | URL): Promise<Answer & { url: URL }> {
		let url = new URL(address);
		for (let i = 0; i < 20; i++) {
			if (url.origin === this.at.url) {
				const page = await this.at.open(url);
				if (page.url.origin === this.at.url) return { url: page.url, status: page.status, headers: {}, text: page.text };
				url = page.url;
				continue;
			}
			const answer = await this.send(url);
			const to = answer.headers.location;
			if (!to) return { ...answer, url };
			url = new URL(to, url);
		}
		throw new Error(`sent around in circles: ${url}`);
	}
}
