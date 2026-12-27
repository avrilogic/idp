// What works in place of people, as the programs and the apps see it.
import { createHash, randomUUID, timingSafeEqual } from 'node:crypto';
import { createServer } from 'node:http';
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { expect, inject, onTestFinished } from 'vitest';
import { Level } from '../../src/lib/gen/idp/v1/rights_pb.js';
import { idp } from './client.js';
import { listen } from './port.js';
import { register } from './program.js';

export const inDays = (days: number) => timestampFromDate(new Date(Date.now() + days * 86_400_000));

/** The manifest of an invented program. */
export const notes = {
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
		admin: { title: 'Administrator', includes: ['editor'], actions: ['people.manage', 'notebook.delete'] }
	}
};

export interface Bundle {
	format: number;
	epoch: number;
	version: number;
	people: Record<string, unknown>;
	keys?: Record<string, { sub: string; name: string; agent: boolean; until?: number; actions: string[]; secrets: { hash: string; until?: number }[] }>;
}

/** Reads a token of a key as a kit does: whose it is and what it may do; undefined if it opens nothing. */
export function holder(bundle: Bundle, token: string) {
	const id = /^idp[ka]_([0-9a-f]{32})_[a-z2-7]{59}$/.exec(token)?.[1];
	const key = id && bundle.keys?.[id];
	if (!key) return undefined;
	const open = (until?: number) => until === undefined || until > Date.now() / 1000;
	const hash = createHash('sha256').update(token).digest();
	const right = key.secrets.some((s) => timingSafeEqual(hash, Buffer.from(s.hash, 'hex')) && open(s.until));
	return right && open(key.until) ? { id, ...key } : undefined;
}

/** A program that understands keys and lets in whom a test says (`lets`): for everybody its first list would have to wait for a yes. */
export async function fieldNotes(url = inject('url'), name = 'Field Notes') {
	const address = `https://notes-${randomUUID()}.example.test`;
	const who = await register({ name, redirect: `${address}/callback` }, url);
	const ask = async (path: string, form: Record<string, string>) => {
		const headers = { Authorization: `Basic ${Buffer.from(`${who.id}:${who.secret}`).toString('base64')}` };
		const res = await fetch(`${url}/permissions/${path}`, { method: 'POST', headers, body: new URLSearchParams(form) });
		expect(res.status).toBe(200);
		return res.json();
	};
	await ask('manifest', { manifest: JSON.stringify(notes) });
	const bundle = (form: Record<string, string> = {}) => ask('bundle', { reads: '2', ...form }) as Promise<Bundle>;
	/** Waits for news until they are the ones meant; other tests change people. */
	const hears = async (now: Bundle, meant: (b: Bundle) => unknown) => {
		while (!meant(now)) now = await bundle({ have: `${now.epoch}.${now.version}`, wait: '25' });
		return now;
	};
	await bundle();
	const lets = (email: string) => idp('client allow', { id: who.id, email }, url);
	return { ...who, address, bundle, hears, lets };
}
export const reading = (programId: string) => ({ programId, level: Level.READ, actions: [] as string[] });

/** An app that says at an address of its own what it is. */
export async function app(name = 'Claude', odd: object = {}) {
	const server = createServer((_, res) => {
		const its = { client_id: address, client_name: name, redirect_uris: ['http://localhost/back'], token_endpoint_auth_method: 'none', ...odd };
		res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(its));
	});
	const address = `http://127.0.0.1:${await listen(server)}/client.json`;
	onTestFinished(() => void server.close());
	return address;
}
