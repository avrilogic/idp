import * as oidc from 'openid-client';
import { describe, expect, inject, it } from 'vitest';
import { idp, newPerson, withHost } from './client.js';
import { call, codeFor, learned, problem, program, redeem, register, userInfo } from './program.js';

describe('what programs ask for', () => {
	it('describes itself and shows its public keys', async () => {
		const url = inject('url');
		const [found, same] = await Promise.all(
			['openid-configuration', 'oauth-authorization-server'].map(async (name) => (await fetch(`${url}/.well-known/${name}`)).json())
		);
		expect(same).toEqual(found);
		expect(found.issuer).toBe(url);
		const res = await fetch(found.jwks_uri);
		expect(res.headers.get('Cache-Control')).toBe('public, max-age=300');
		const { keys } = (await res.json()) as { keys: Record<string, string>[] };
		expect(keys.map((k) => k.alg).sort()).toEqual(['ES256', 'RS256']);
		for (const key of keys) {
			expect(key).toMatchObject({ use: 'sig', kid: expect.any(String) });
			expect(Object.keys(key)).not.toEqual(expect.arrayContaining(['d']));
		}
	});

	it('answers about the tokens of a program to it alone, and drops them', async () => {
		const { browser: b } = await newPerson();
		const [p, other] = await Promise.all([program({ everybody: true }), program({ everybody: true })]);
		const { access, claims } = learned(await p.login(b));
		const told = await oidc.tokenIntrospection(p.config, access);
		expect(told).toMatchObject({ active: true, client_id: p.id, sub: claims.sub, sid: claims.sid, scope: 'openid email profile' });
		expect(await oidc.tokenIntrospection(other.config, access)).toEqual({ active: false });
		await oidc.tokenRevocation(other.config, access);
		expect((await userInfo(access)).status).toBe(200);
		expect((await userInfo(access, inject('otherUrl'))).status).toBe(401);
		await oidc.tokenRevocation(p.config, access);
		await oidc.tokenRevocation(p.config, access);
		expect((await userInfo(access)).status).toBe(401);
		expect(await oidc.tokenIntrospection(p.config, access)).toEqual({ active: false });
		for (const path of ['introspect', 'revoke']) {
			expect((await call(path, { token: access })).status).toBe(401);
		}
		expect((await fetch(`${inject('url')}/oauth/userinfo`)).headers.get('WWW-Authenticate')).toBe('Bearer');
	});

	it('serves programs, and nobody else, under the internal name', async () => {
		const [host, internal] = ['id', 'idp'].map((name) => `${name}-${crypto.randomUUID()}.test`) as [string, string];
		await idp('tenant create', { name: 'T', 'internal-host': internal }, `http://${host}`);
		const { id, secret } = await register({ everybody: true }, `http://${host}`);
		const ask = (path: string, method?: string, form?: Record<string, string>) => withHost(internal, path, method, form);
		expect(JSON.parse((await ask('/oauth/keys')).text).keys).toHaveLength(2);
		const client = { client_id: id, client_secret: secret! };
		for (const [path, form, status] of [
			['/oauth/token', { ...client, grant_type: 'authorization_code', code: 'x' }, 400],
			['/oauth/introspect', { ...client, token: 'x' }, 200],
			['/oauth/revoke', { ...client, token: 'x' }, 200],
			['/oauth/par', client, 400]
		] as const) {
			expect((await ask(path, 'POST', form)).status, path).toBe(status);
		}
		expect((await ask('/oauth/userinfo')).status).toBe(401);
		for (const path of ['/oauth/authorize', '/oauth/logout', '/.well-known/oauth-authorization-server', '/signin', '/oauth/keys/']) {
			expect((await ask(path)).status, path).toBe(404);
		}
		// Whichever name is called, idp has one address for people and in tokens.
		// A program stays at the name that it has called.
		for (const name of [host, internal]) {
			expect(JSON.parse((await withHost(name, '/.well-known/openid-configuration')).text)).toMatchObject({
				issuer: `http://${host}`,
				authorization_endpoint: `http://${host}/oauth/authorize`,
				end_session_endpoint: `http://${host}/oauth/logout`,
				token_endpoint: `http://${name}/oauth/token`,
				jwks_uri: `http://${name}/oauth/keys`,
				pushed_authorization_request_endpoint: `http://${name}/oauth/par`
			});
		}
	});
});

describe('signing out from a program', () => {
	const BYE = 'https://program.example.test/bye';

	it('goes back to the program when it names the session', async () => {
		const { browser: b } = await newPerson();
		const [p, second] = await Promise.all([program({ everybody: true }), program({ everybody: true })]);
		const { id, access } = learned(await p.login(b));
		const other = learned(await second.login(b));
		const to = oidc.buildEndSessionUrl(p.config, {
			id_token_hint: id,
			post_logout_redirect_uri: `${p.address}/bye`,
			state: 'a&b'
		});
		const res = await b.send(to);
		expect([res.status, res.headers.get('Location')]).toEqual([303, `${p.address}/bye?state=a%26b`]);
		for (const token of [access, other.access]) expect((await userInfo(token)).status).toBe(401);
		expect((await p.login(b)).url.pathname).toBe('/signin');
		// Once more, with nobody signed in.
		expect((await b.send(to)).headers.get('Location')).toBe(`${p.address}/bye?state=a%26b`);
	});

	it('asks the person otherwise', async () => {
		const [p, ada, bob] = await Promise.all([register({ everybody: true, 'after-logout': BYE }), newPerson(), newPerson()]);
		const b = ada.browser;
		const bobs = (await redeem(p, await codeFor(bob.browser, p.id))).body.id_token as string;
		const params = { client_id: p.id, post_logout_redirect_uri: BYE };
		const leave = (more = {}) => b.open(`/oauth/logout?${new URLSearchParams({ ...params, ...more })}`);
		for (const more of [{}, { id_token_hint: 'x' }, { id_token_hint: bobs }]) {
			const { url } = await leave(more);
			expect(url.pathname).toBe('/signout');
			expect(Object.fromEntries(url.searchParams)).toEqual({ ...params, ...more });
		}
		// Another site cannot say yes for them.
		expect((await b.post('/oauth/logout', { ...params, confirm: 'yes' })).url.pathname).toBe('/signout');
		expect((await leave({ confirm: 'yes' })).url.pathname).toBe('/signout');
		await b.me.getMe({});

		const yes = (form: Record<string, string>) => {
			const headers = { 'Sec-Fetch-Site': 'same-origin', Origin: b.url };
			return b.open('/oauth/logout', { method: 'POST', body: new URLSearchParams({ ...form, confirm: 'yes' }), headers });
		};
		expect((await yes(params)).url.href).toBe(BYE);
		expect(problem(await leave({ post_logout_redirect_uri: `${BYE}/` }))).toBe('/signout?done=yes&back=no');
		expect(problem(await yes({ post_logout_redirect_uri: BYE }))).toBe('/signout?done=yes&back=no');
		expect(problem(await yes({}))).toBe('/signout?done=yes');
	});
});
