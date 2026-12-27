import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { describe, expect, inject, it, onTestFinished } from 'vitest';
import { Browser, idp, newAccount, newPerson } from './client.js';
import { authorize, call, learned, problem, program, redeem, refusal, register } from './program.js';

describe('programs that push and sign', () => {
	/** A file with the public half of a new key, and the private half. */
	async function newKey(alg = 'ES256') {
		const { publicKey, privateKey } = await generateKeyPair(alg, { extractable: true });
		const dir = mkdtempSync(join(tmpdir(), 'idp-key-'));
		onTestFinished(() => rmSync(dir, { recursive: true }));
		const write = async (key: CryptoKey) => {
			const file = join(dir, `${crypto.randomUUID()}.json`);
			writeFileSync(file, JSON.stringify(await exportJWK(key)));
			return file;
		};
		return { file: await write(publicKey), privateFile: await write(privateKey), key: privateKey };
	}

	it('signs in with a pushed request, with a secret and with a key', async () => {
		const { browser: b, email } = await newPerson();
		const { file, key } = await newKey();
		for (const p of [
			await program({ everybody: true }, { push: true }),
			await program({ everybody: true, public: true }, { push: true }),
			await program({ everybody: true, key: file }, { push: true, key })
		]) {
			expect(learned(await p.login(b)).claims.email).toBe(email);
		}
	});

	it('keeps a pushed request for the first browser, for one code (T7)', async () => {
		const [p, ada, bob] = await Promise.all([register({ everybody: true }), newAccount(), newPerson()]);
		const { client_id: _, ...form } = Object.fromEntries(new URL(authorize(p.id)).searchParams);
		const push = () => call('par', { ...form, client_id: p.id, client_secret: p.secret });
		const { status, body } = await push();
		expect([status, body.expires_in]).toEqual([201, 90]);
		const address = `/oauth/authorize?${new URLSearchParams({ client_id: p.id, request_uri: String(body.request_uri) })}`;
		const b = new Browser();
		// Reloading in the first browser is fine, whatever else is in the address.
		for (const more of ['', '', '&redirect_uri=https://evil.test/']) {
			expect((await b.open(address + more)).url.pathname).toBe('/signin');
		}
		expect(problem(await bob.browser.open(address))).toBe('/problem?reason=request-over');
		await b.enter(ada);
		const { url } = await b.open(address);
		expect((await redeem(p, url.searchParams.get('code')!)).status).toBe(200);
		expect(problem(await b.open(address))).toBe('/problem?reason=request-over');

		// Another program cannot use it, and idp fetches no address.
		const again = String((await push()).body.request_uri);
		const other = await register({ everybody: true });
		for (const [id, uri] of [
			[other.id, again],
			[p.id, 'https://program.example.test/request.jwt'],
			[p.id, 'urn:ietf:params:oauth:request_uri:nothing']
		] as const) {
			const page = await b.open(`/oauth/authorize?${new URLSearchParams({ client_id: id, request_uri: uri })}`);
			expect(problem(page)).toBe('/problem?reason=request-over');
		}
		for (const [changes, error] of [
			[{ client_secret: 'x' }, 'invalid_client'],
			[{ redirect_uri: 'https://evil.test/' }, 'invalid_request'],
			[{ request_uri: again }, 'invalid_request'],
			[{ scope: 'email' }, 'invalid_scope']
		] as const) {
			const { body } = await call('par', { ...form, client_id: p.id, client_secret: p.secret, ...changes });
			expect(body.error, JSON.stringify(changes)).toBe(error);
		}
	});

	it('believes a signature for idp alone, for minutes, once (FR-045, FR-046)', async () => {
		const { file, privateFile, key } = await newKey();
		const { id } = await register({ everybody: true, key: file });
		const { key: strange } = await newKey();
		const url = inject('url');
		const now = Math.floor(Date.now() / 1000);
		const sign = (changes: object = {}, by: CryptoKey | Uint8Array = key, alg = 'ES256') =>
			new SignJWT({ iss: id, sub: id, aud: url, exp: now + 60, jti: crypto.randomUUID(), ...changes })
				.setProtectedHeader({ alg })
				.sign(by);
		const push = async (client_assertion: string, more = {}) => {
			const { client_id: _, ...form } = Object.fromEntries(new URL(authorize(id)).searchParams);
			const client_assertion_type = 'urn:ietf:params:oauth:client-assertion-type:jwt-bearer';
			return (await call('par', { ...form, client_id: id, client_assertion, client_assertion_type, ...more })).status;
		};
		const good = await sign();
		expect(await push(good)).toBe(201);
		expect(await push(good), 'the same once more').toBe(401);
		const secret = new TextEncoder().encode(JSON.stringify(await exportJWK(key)));
		for (const [what, assertion] of [
			['another address of idp', sign({ aud: `${url}/oauth/par` })],
			['the internal address', sign({ aud: 'https://idp.internal' })],
			['one more audience', sign({ aud: [url, 'https://evil.test'] })],
			['over', sign({ exp: now - 1 })],
			['valid for ever', sign({ exp: now + 86400 })],
			['no id', sign({ jti: undefined })],
			['another program', sign({ iss: 'other', sub: 'other' })],
			['another key', sign({}, strange)],
			['HMAC', sign({}, secret, 'HS256')]
		] as const) {
			expect(await push(await assertion), what).toBe(401);
		}
		expect(await push(await sign(), { client_secret: 'x' }), 'two proofs').toBe(400);
		expect(await push('', { client_secret: 'x' }), 'a secret instead').toBe(401);

		// Such a program has to push.
		const { browser: b } = await newPerson();
		expect(refusal(await b.open(authorize(id)))).toBe('invalid_request');
		// And idp does not want to know the private half.
		await expect(register({ key: privateFile })).rejects.toThrow('this is the private key');
	});
});
