// Starts a backend for the contract tests: the same tests for every backend.
//
//   IDP_BIN                 command that runs the backend, e.g. ../backend/bin/idp
//   IDP_TEST_DATABASE_URL   default: idp_test of compose.yml
//   IDP_TEST_SMTP_HOST      default: the mail server of compose.yml, and
//   IDP_TEST_MAILBOX_URL    its page, where the tests read the mails
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { TestProject } from 'vitest/node';
import { command, type Backend } from './command.js';
import { startInbox } from './inbox.js';
import { startIssuer } from './issuer.js';
import { listen } from './port.js';

declare module 'vitest' {
	export interface ProvidedContext {
		/** Two tenants of one service, told apart by the host alone. */
		url: string;
		otherUrl: string;
		backend: Backend;
		mailbox: string;
		/** Another service to sign in with (issuer.ts). */
		issuer: string;
		/** Where reports go (inbox.ts). */
		inbox: string;
	}
}

// Every run meets the database of the run before, which knows its key.
const TEST_KEY = `test ${Buffer.alloc(32, 'only for tests').toString('base64')}`;

async function freePort(): Promise<number> {
	const server = createServer();
	const port = await listen(server);
	await new Promise((done) => server.close(done));
	return port;
}

async function ready(url: string, backend: ChildProcess) {
	for (let i = 0; i < 100; i++) {
		if (backend.exitCode !== null) throw new Error(`the backend stopped with code ${backend.exitCode}`);
		const up = await fetch(url + '/readyz').then(
			(r) => r.ok,
			() => false
		);
		if (up) return;
		await new Promise((done) => setTimeout(done, 100));
	}
	throw new Error('the backend did not become ready within 10 seconds');
}

// For pictures that others see (tests/browser/guide.test.ts): a name that looks
// like one, and backups, so that nothing is amiss.
const pictures = !!process.env.IDP_PICTURE_SCALE;

export default async function setup(project: TestProject) {
	const [bin, ...args] = (process.env.IDP_BIN ?? '').split(' ').filter(Boolean);
	if (!bin) throw new Error('set IDP_BIN to the command that runs the backend');
	const dir = mkdtempSync(join(tmpdir(), 'idp-test-'));
	const keys = join(dir, 'sealing.keys');
	writeFileSync(keys, TEST_KEY);
	const pair = pictures && (await command({ bin, args, env: {} }, 'backup', 'new-key'));
	const backups: Record<string, string> = pair ? { IDP_BACKUP_DIR: dir, IDP_BACKUP_KEY: pair.match(/age1\w+/)![0] } : {};
	const issuer = await startIssuer();
	const inbox = await startInbox();

	// New tenants for every run, so runs do not disturb each other in one
	// database. A port that a run had before is taken there.
	let port = 0;
	let backend: Backend;
	for (let i = 0; ; i++) {
		port = await freePort();
		backend = {
			bin,
			args,
			env: {
				IDP_DATABASE_URL:
					process.env.IDP_TEST_DATABASE_URL ?? 'postgres://idp:idp@127.0.0.1:5440/idp_test?sslmode=disable',
				IDP_SEALING_KEY_FILE: keys,
				IDP_ADDR: `127.0.0.1:${port}`,
				IDP_PLAIN_HTTP: 'true',
				// Every browser of the tests says where it is, or the limits of
				// one test would hit the next.
				IDP_TRUST_PROXY: 'true',
				IDP_UPSTREAMS: `Test=${issuer.url}`,
				IDP_SMTP_HOST: process.env.IDP_TEST_SMTP_HOST ?? '127.0.0.1:1025',
				IDP_SMTP_PLAIN: 'true',
				IDP_MAIL_FROM: 'Idp <idp@example.test>',
				IDP_POSTGATE_URL: inbox.url,
				IDP_POSTGATE_KEY: inbox.key,
				...backups
			}
		};
		try {
			// Nobody waits here for what else somebody changes: server/src/mail/pg.rs does.
			const create = (host: string, name: string) =>
				command(backend, 'tenant', 'create', '--host', `${host}:${port}`, '--name', pictures ? 'At home' : name, '--gather-minutes', '0');
			await create('127.0.0.1', 'First');
			await create('localhost', 'Second');
			break;
		} catch (err) {
			if (i === 5 || !String(err).includes('already a tenant')) throw err;
		}
	}

	const service = spawn(bin, [...args, 'serve'], {
		env: { ...process.env, ...backend.env },
		stdio: ['ignore', 'inherit', 'inherit']
	});
	const stop = () => {
		service.kill();
		issuer.stop();
		inbox.stop();
		rmSync(dir, { recursive: true });
	};
	const url = `http://127.0.0.1:${port}`;
	try {
		await ready(url, service);
		if (pictures) await command(backend, 'backup', 'now');
	} catch (err) {
		stop();
		throw err;
	}
	project.provide('url', url);
	project.provide('otherUrl', `http://localhost:${port}`);
	project.provide('backend', backend);
	project.provide('issuer', issuer.url);
	project.provide('inbox', inbox.url);
	project.provide('mailbox', process.env.IDP_TEST_MAILBOX_URL ?? 'http://127.0.0.1:8025');
	return stop;
}
