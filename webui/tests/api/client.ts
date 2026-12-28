import { randomInt } from 'node:crypto';
import { request } from 'node:http';
import { Code, ConnectError, createClient } from '@connectrpc/connect';
import { createConnectTransport } from '@connectrpc/connect-web';
import { expect, inject } from 'vitest';
import { AddressService } from '../../src/lib/gen/idp/v1/address_pb.js';
import { AgentService } from '../../src/lib/gen/idp/v1/agent_pb.js';
import { FactorService } from '../../src/lib/gen/idp/v1/factor_pb.js';
import { JoinService } from '../../src/lib/gen/idp/v1/join_pb.js';
import { LogService } from '../../src/lib/gen/idp/v1/log_pb.js';
import { MeService } from '../../src/lib/gen/idp/v1/me_pb.js';
import { MoveService } from '../../src/lib/gen/idp/v1/move_pb.js';
import { NotificationService } from '../../src/lib/gen/idp/v1/notification_pb.js';
import { OutpostService } from '../../src/lib/gen/idp/v1/outpost_pb.js';
import { PairingService } from '../../src/lib/gen/idp/v1/pairing_pb.js';
import { PeopleService } from '../../src/lib/gen/idp/v1/people_pb.js';
import { ProgramService } from '../../src/lib/gen/idp/v1/program_pb.js';
import { RecoveryService } from '../../src/lib/gen/idp/v1/recovery_pb.js';
import { ReportService } from '../../src/lib/gen/idp/v1/report_pb.js';
import { RightsService } from '../../src/lib/gen/idp/v1/rights_pb.js';
import { MailService, SettingsService } from '../../src/lib/gen/idp/v1/settings_pb.js';
import { SignInService } from '../../src/lib/gen/idp/v1/signin_pb.js';
import { UpstreamService } from '../../src/lib/gen/idp/v1/upstream_pb.js';
import { VisitService } from '../../src/lib/gen/idp/v1/visit_pb.js';
import { command } from './command.js';

/** An address nobody else in the tests has. */
export const somewhere = () => `10.${randomInt(256)}.${randomInt(256)}.${randomInt(1, 255)}`;

/** Where a browser has arrived. */
export interface Page {
	url: URL;
	status: number;
	text: string;
	headers: Headers;
}

const local = ['127.0.0.1', 'localhost'];

/** A browser of its own: a cookie jar and a place in the world. */
export class Browser {
	/** The cookies of idp. Other sites have a jar of their own. */
	cookies = new Map<string, string>();
	private others = new Map<string, Map<string, string>>();
	/** The Set-Cookie headers of the last answer. */
	setCookies: string[] = [];
	/** Headers a browser or the proxy would add. */
	headers: Record<string, string>;

	constructor(
		readonly url = inject('url'),
		address = somewhere()
	) {
		this.headers = { 'X-Forwarded-For': address, 'User-Agent': 'Test browser' };
	}

	private jar(url: URL) {
		if (url.origin === this.url) return this.cookies;
		const jar = this.others.get(url.origin) ?? new Map<string, string>();
		this.others.set(url.origin, jar);
		return jar;
	}

	/** One request; `strange` is one that another site made it send. */
	async send(address: string | URL, init: RequestInit = {}, strange = false): Promise<Response> {
		const url = new URL(address, this.url);
		const headers = new Headers(init.headers);
		const jar = this.jar(url);
		if (jar.size && !strange) headers.set('Cookie', [...jar].map(([k, v]) => `${k}=${v}`).join('; '));
		for (const [k, v] of Object.entries(this.headers)) headers.set(k, v);
		const res = await fetch(url, { ...init, headers, redirect: 'manual' });
		this.setCookies = res.headers.getSetCookie();
		for (const set of this.setCookies) {
			const [name = '', value = ''] = set.split(';')[0]!.split('=');
			if (value) jar.set(name, value);
			else jar.delete(name);
		}
		return res;
	}

	/**
	 * Opens an address and goes where it is sent, up to a page of the web app
	 * (the tests run without it) or a site that does not exist.
	 */
	async open(address: string | URL, init?: RequestInit, strange = false): Promise<Page> {
		let url = new URL(address, this.url);
		let res = await this.send(url, init, strange);
		for (let i = 0; i < 10; i++) {
			const to = res.headers.get('Location');
			const page = { url, status: res.status, text: '', headers: res.headers };
			if (!to) return { ...page, text: await res.text() };
			await res.body?.cancel();
			url = new URL(to, url);
			const app = url.origin === this.url && !/^\/(oauth|agents|\.well-known)\//.test(url.pathname);
			if (app || !local.includes(url.hostname)) return { ...page, url };
			res = await this.send(url);
		}
		throw new Error(`sent around in circles: ${url}`);
	}

	/** A form that another site makes the browser send; no cookie goes along. */
	post(address: string, form: Record<string, string>): Promise<Page> {
		const headers = { 'Sec-Fetch-Site': 'cross-site', Origin: 'https://other.example.test' };
		return this.open(address, { method: 'POST', body: new URLSearchParams(form), headers }, true);
	}

	private transport = createConnectTransport({
		baseUrl: 'http://set.by.fetch',
		fetch: (input, init) => this.send(new URL(String(input)).pathname, init)
	});
	signIn = createClient(SignInService, this.transport);
	me = createClient(MeService, this.transport);
	factor = createClient(FactorService, this.transport);
	people = createClient(PeopleService, this.transport);
	program = createClient(ProgramService, this.transport);
	move = createClient(MoveService, this.transport);
	pairing = createClient(PairingService, this.transport);
	outpost = createClient(OutpostService, this.transport);
	join = createClient(JoinService, this.transport);
	recovery = createClient(RecoveryService, this.transport);
	address = createClient(AddressService, this.transport);
	rights = createClient(RightsService, this.transport);
	settings = createClient(SettingsService, this.transport);
	mail = createClient(MailService, this.transport);
	log = createClient(LogService, this.transport);
	upstream = createClient(UpstreamService, this.transport);
	visit = createClient(VisitService, this.transport);
	agent = createClient(AgentService, this.transport);
	report = createClient(ReportService, this.transport);
	notification = createClient(NotificationService, this.transport);

	/** The first step of the sign-in page. For a plain account it is the only one. */
	async enter(who: { email: string; password: string }) {
		const { attempt } = await this.signIn.beginAttempt({});
		const { missing } = await this.signIn.tryPassword({ ...who, attempt });
		return { attempt, missing };
	}
}

export async function signedIn(who: { email: string; password: string }, url?: string, agent?: string): Promise<Browser> {
	const b = new Browser(url);
	if (agent) b.headers['User-Agent'] = agent;
	await b.enter(who);
	return b;
}

/** What a command gets: `true` stands alone, a list is there several times. */
export type Flags = Record<string, string | string[] | true>;

/** Runs a command for a tenant, e.g. `account suspend`. */
export function idp(words: string, flags: Flags, url = inject('url')): Promise<string> {
	const all: Flags = { host: new URL(url).host, ...flags };
	const args = Object.entries(all).flatMap(([k, v]) => (v === true ? [`--${k}`] : [v].flat().flatMap((one) => [`--${k}`, one])));
	return command(inject('backend'), ...words.split(' '), ...args);
}

export async function newAccount(part: { email?: string; name?: string } = {}, url?: string) {
	const { email = `p-${crypto.randomUUID()}@example.test`, name = 'Person' } = part;
	const said = await idp('account create', { email, name }, url);
	const password = said.match(/password \(shown once\): (\S+)/)?.[1];
	if (!password) throw new Error(`no password in: ${said}`);
	return { email, password };
}

/** Enters a wrong password `times` times, each from somewhere else. */
export async function guess(email: string, times: number) {
	const wrong = () => refused(new Browser().enter({ email, password: 'x' }), Code.Unauthenticated);
	for (let left = times; left > 0; left -= 20) {
		await Promise.all(Array.from({ length: Math.min(left, 20) }, wrong));
	}
}

/** A browser signed in with a new account. */
export async function newPerson(url?: string, part = {}) {
	const who = await newAccount(part, url);
	return { browser: await signedIn(who, url), ...who };
}

/** Expects a call to fail with this code and returns the message. */
export async function refused(call: Promise<unknown>, code: Code): Promise<string> {
	const err = await call.then(
		() => undefined,
		(e) => ConnectError.from(e)
	);
	expect(err && Code[err.code], err?.message ?? 'the call went through').toBe(Code[code]);
	return err!.rawMessage;
}

/** A request with a Host header of our choice, which fetch does not allow. */
export function withHost(
	host: string,
	path: string,
	method = 'GET',
	form?: Record<string, string>
): Promise<{ status: number; text: string }> {
	return new Promise((done, fail) => {
		const headers = { Host: host, 'Content-Type': form ? 'application/x-www-form-urlencoded' : 'application/json' };
		const req = request(inject('url') + path, { method, headers }, async (res) => {
			let text = '';
			for await (const part of res) text += part;
			done({ status: res.statusCode!, text });
		});
		req.on('error', fail);
		req.end(method === 'GET' ? undefined : form ? new URLSearchParams(form).toString() : '{}');
	});
}

/** What is new at the bell of somebody, the newest first. */
export async function newTo(b: Browser): Promise<string[]> {
	const { entries } = await b.notification.listNotifications({ onlyNew: true });
	return entries.map((e) => e.title);
}

interface Mail {
	Subject: string;
	Text: string;
	HTML: string;
}

/** Almost every test signs in with several browsers; only one asks for these mails. */
export const NEW_BROWSER = 'Somebody signed in with a new browser';

/** What administrators get when another test uses a command for a bad day. */
export const EMERGENCY = 'subject:"Emergency"';

/** The mails to an address in the test mail server, the newest first. */
export async function mailsTo(email: string, atLeast = 1, about = `-subject:"${NEW_BROWSER}" -${EMERGENCY}`): Promise<Mail[]> {
	const mailbox = inject('mailbox');
	for (let i = 0; i < 50; i++) {
		const res = await fetch(`${mailbox}/api/v1/search?query=${encodeURIComponent(`to:"${email}" ${about}`)}`);
		const { messages } = (await res.json()) as { messages: { ID: string }[] };
		if (messages.length >= atLeast) {
			const read = async ({ ID }: { ID: string }) => (await fetch(`${mailbox}/api/v1/message/${ID}`)).json() as Promise<Mail>;
			return Promise.all(messages.map(read));
		}
		await new Promise((done) => setTimeout(done, 100));
	}
	throw new Error(`no mail to ${email}`);
}

/** The code or the token in the newest mail to an address, once so many are there. */
export async function fromMail(email: string, atLeast = 1): Promise<string> {
	const [{ Text }] = (await mailsTo(email, atLeast)) as [Mail];
	const found = Text.match(/#(\w+)|\b(\d{4} \d{4})\b/);
	expect(found, Text).toBeTruthy();
	return found![1] ?? found![2]!;
}
