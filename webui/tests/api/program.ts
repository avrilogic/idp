// Programs that let people sign in with idp.
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { createServer } from 'node:http';
import { text } from 'node:stream/consumers';
import { exportJWK, generateKeyPair, SignJWT, type GenerateKeyPairResult } from 'jose';
import * as oidc from 'openid-client';
import { expect, inject, onTestFinished } from 'vitest';
import { idp, type Browser, type Flags, type Page } from './client.js';
import { listen } from './port.js';

/** Registers a program and returns its id and secret. */
export async function register(flags: Flags = {}, url = inject('url')) {
	const id = `p-${randomUUID()}`;
	const said = await idp('client create', { id, name: 'Program', redirect: AWAY, ...flags }, url);
	return { id, secret: said.match(/secret \(shown once\): (\S+)/)?.[1] };
}

/**
 * What a program does that connects itself with a line
 * (specs/012-pairing/contracts/http.md). `said` changes what it says.
 */
export async function connect(line: string, said: Record<string, unknown> = {}, keys?: GenerateKeyPairResult) {
	const [issuer, parts] = line.split('/#');
	const pairing = new URLSearchParams(parts).get('key');
	const at = `${issuer}/oauth/register`;
	keys ??= await generateKeyPair('ES256');
	const jwk = await exportJWK(keys.publicKey);
	const claims = { htm: 'POST', htu: at, jti: randomUUID() };
	const proof = new SignJWT(claims).setProtectedHeader({ alg: 'ES256', typ: 'dpop+jwt', jwk }).setIssuedAt();
	const headers = { DPoP: await proof.sign(keys.privateKey), 'Content-Type': 'application/json' };
	const res = await fetch(at, {
		method: 'POST',
		headers: pairing ? { ...headers, Authorization: `Bearer ${pairing}` } : headers,
		body: JSON.stringify({
			redirect_uris: [AWAY],
			token_endpoint_auth_method: 'private_key_jwt',
			software_id: 'field_notes',
			software_version: '1.4.0',
			jwks: { keys: [jwk] },
			idp_accounts: ['link'],
			...said
		})
	});
	return { keys, status: res.status, body: (await res.json()) as { client_id?: string; error?: string; redirect_uris?: string[]; code?: string; link?: string } };
}

/** Where a program is that does not exist: a browser stops there. */
export const AWAY = 'https://program.example.test/callback';

/**
 * A program as a real HTTP server, built on a library that others use too.
 * `/login` sends the browser to idp, `/callback` answers with what the program
 * has learned. With `outs` it wants to hear of sign-outs (`/out`) and answers
 * with these codes, one after the other. With a `line` it connects itself.
 */
export async function program(flags: Flags = {}, more: { push?: boolean; key?: CryptoKey; outs?: number[]; line?: string } = {}) {
	const heard: string[] = [];
	const server = createServer((req, res) => {
		const url = new URL(req.url!, address);
		if (url.pathname === '/out') {
			void text(req).then((body) => {
				heard.push(new URLSearchParams(body).get('logout_token')!);
				res.writeHead(more.outs!.shift() ?? 200).end();
			});
			return;
		}
		const answer = url.pathname === '/login' ? login(url) : callback(url);
		answer.then(
			(to) => {
				if (to instanceof URL) res.writeHead(302, { Location: to.href }).end();
				else res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(to));
			},
			(err) => {
				const { error, error_description } = err as Record<string, string>;
				res.writeHead(403).end(JSON.stringify({ error: error ?? String(err), error_description }));
			}
		);
	});
	const address = `http://127.0.0.1:${await listen(server)}`;
	onTestFinished(() => void server.close());

	const out: Flags = more.outs ? { 'backchannel-logout': `${address}/out` } : {};
	const mine = { redirect: `${address}/callback`, 'after-logout': `${address}/bye`, ...out };
	const joined = more.line ? await connect(more.line, { redirect_uris: [mine.redirect] }) : undefined;
	if (joined) more = { ...more, push: true, key: joined.keys.privateKey };
	const { id, secret } = joined ? { id: joined.body.client_id!, secret: undefined } : await register({ ...mine, ...flags });
	const proof = more.key ? oidc.PrivateKeyJwt(more.key) : secret ? oidc.ClientSecretBasic(secret) : oidc.None();
	const config = await oidc.discovery(
		new URL(more.line?.split('/#')[0] ?? inject('url')),
		id,
		{ id_token_signed_response_alg: flags.rs256 ? 'RS256' : 'ES256' },
		proof,
		{ execute: [oidc.allowInsecureRequests, oidc.enableNonRepudiationChecks] }
	);

	const waiting = new Map<string, { verifier: string; nonce: string }>();

	async function login(url: URL): Promise<URL> {
		const [verifier, state, nonce] = [oidc.randomPKCECodeVerifier(), oidc.randomState(), oidc.randomNonce()];
		waiting.set(state, { verifier, nonce });
		const params = {
			redirect_uri: `${address}/callback`,
			scope: 'openid email profile',
			code_challenge: await oidc.calculatePKCECodeChallenge(verifier),
			code_challenge_method: 'S256',
			state,
			nonce,
			...Object.fromEntries(url.searchParams)
		};
		return more.push ? oidc.buildAuthorizationUrlWithPAR(config, params) : oidc.buildAuthorizationUrl(config, params);
	}

	async function callback(url: URL) {
		const state = url.searchParams.get('state') ?? '';
		const { verifier, nonce } = waiting.get(state)!;
		const tokens = await oidc.authorizationCodeGrant(config, url, {
			pkceCodeVerifier: verifier,
			expectedNonce: nonce,
			expectedState: state,
			idTokenExpected: true
		});
		return { claims: tokens.claims(), access: tokens.access_token, id: tokens.id_token };
	}

	return { id, address, config, heard, login: (b: Browser, how = '') => b.open(`${address}/login${how}`) };
}

/** What `/callback` of a program answered. */
export function learned(page: Page) {
	if (page.status !== 200) throw new Error(`${page.status} at ${page.url}: ${page.text}`);
	return JSON.parse(page.text) as { claims: Record<string, unknown> & { sub: string }; access: string; id: string };
}

export const verifier = randomBytes(32).toString('base64url');
export const challenge = createHash('sha256').update(verifier).digest('base64url');

/** The address a program sends a browser to, with some parameters changed or left out. */
export function authorize(id: string, changes: Record<string, string | undefined> = {}, url = inject('url')): string {
	const all = {
		client_id: id,
		redirect_uri: AWAY,
		response_type: 'code',
		scope: 'openid',
		code_challenge: challenge,
		code_challenge_method: 'S256',
		...changes
	};
	const kept = Object.entries(all).filter((e): e is [string, string] => e[1] !== undefined);
	return `${url}/oauth/authorize?${new URLSearchParams(kept)}`;
}

/** A code for a program, as it stands in the address the browser is sent to. */
export async function codeFor(b: Browser, id: string, changes: Record<string, string | undefined> = {}) {
	const { url } = await b.open(authorize(id, changes, b.url));
	const code = url.searchParams.get('code');
	if (!code) throw new Error(`no code in ${url}`);
	return code;
}

/** A program calls an endpoint. */
export async function call(path: string, form: Record<string, string | undefined>, url = inject('url')) {
	const kept = Object.entries(form).filter((e): e is [string, string] => e[1] !== undefined);
	const res = await fetch(`${url}/oauth/${path}`, { method: 'POST', body: new URLSearchParams(kept) });
	return { status: res.status, headers: res.headers, body: (await res.json()) as Record<string, unknown> };
}

/** Redeems a code of `codeFor`, with some parameters changed or left out. */
export function redeem(
	who: { id: string; secret?: string },
	code: string,
	changes: Record<string, string | undefined> = {},
	url?: string
) {
	const form = {
		grant_type: 'authorization_code',
		client_id: who.id,
		client_secret: who.secret,
		redirect_uri: AWAY,
		code_verifier: verifier,
		code,
		...changes
	};
	return call('token', form, url);
}

/** The status with which idp answers the holder of an access token. */
export async function userInfo(token: unknown, url = inject('url')) {
	const res = await fetch(`${url}/oauth/userinfo`, { headers: { Authorization: `Bearer ${token}` } });
	return { status: res.status, body: (await res.json()) as Record<string, unknown> };
}

/** Signs in on the page idp shows and goes on to the program. */
export async function through(b: Browser, page: { url: URL }, who: { email: string; password: string }) {
	expect(page.url.pathname).toBe('/signin');
	await b.enter(who);
	return b.open(page.url.searchParams.get('next')!);
}

/** The error a program gets, and nothing else that would help it. */
export function refusal({ url }: { url: URL }) {
	expect(url.origin + url.pathname).toBe(AWAY);
	expect(url.searchParams.get('iss')).toBe(inject('url'));
	expect(url.searchParams.has('code')).toBe(false);
	return url.searchParams.get('error');
}

/** The page a browser is sent to when there is nobody to answer. */
export const problem = ({ url }: { url: URL }) => url.pathname + url.search;
