// Another service that says who somebody is, like Google. It remembers nothing:
// its codes carry what it will be asked, so a test can make it say anything.
import { createHash, generateKeyPairSync, sign, type KeyObject } from 'node:crypto';
import { createServer } from 'node:http';
import { listen } from './port.js';

export const CLIENT = { clientId: 'idp-at-test', clientSecret: 'a-secret-of-the-tests' };

/** What to change about an answer that is right. */
export interface Odd {
	claims?: Record<string, unknown>;
	/** Somebody else's key signs. */
	forged?: boolean;
}

interface Code extends Odd {
	nonce: string;
	challenge: string;
	redirect: string;
}

/** Where the browser goes with what the service says about somebody. */
export function comeBack(asked: string, claims: Record<string, unknown>, odd: Odd = {}): { code: string; state: string; url: URL } {
	const q = new URL(asked).searchParams;
	const all: Code = {
		claims: { ...claims, ...odd.claims },
		forged: odd.forged,
		nonce: q.get('nonce')!,
		challenge: q.get('code_challenge')!,
		redirect: q.get('redirect_uri')!
	};
	const code = Buffer.from(JSON.stringify(all)).toString('base64url');
	const url = new URL(all.redirect);
	url.search = new URLSearchParams({ code, state: q.get('state')! }).toString();
	return { code, state: q.get('state')!, url };
}

const part = (o: object) => Buffer.from(JSON.stringify(o)).toString('base64url');

function idToken(key: KeyObject, claims: object): string {
	const text = `${part({ alg: 'ES256', kid: 'one' })}.${part(claims)}`;
	return `${text}.${sign('sha256', Buffer.from(text), { key, dsaEncoding: 'ieee-p1363' }).toString('base64url')}`;
}

/** Starts it at an address of its own. */
export async function startIssuer(): Promise<{ url: string; stop: () => void }> {
	const [ours, theirs] = [0, 1].map(() => generateKeyPairSync('ec', { namedCurve: 'P-256' })) as [
		{ publicKey: KeyObject; privateKey: KeyObject },
		{ publicKey: KeyObject; privateKey: KeyObject }
	];
	const server = createServer(async (req, res) => {
		const url = new URL(req.url!, `http://${req.headers.host}`);
		const json = (body: object, status = 200) => res.writeHead(status, { 'Content-Type': 'application/json' }).end(JSON.stringify(body));
		switch (url.pathname) {
			case '/.well-known/openid-configuration':
				return json({
					issuer: url.origin,
					authorization_endpoint: `${url.origin}/authorize`,
					token_endpoint: `${url.origin}/token`,
					jwks_uri: `${url.origin}/keys`
				});
			case '/keys':
				return json({ keys: [{ ...ours.publicKey.export({ format: 'jwk' }), kid: 'one', use: 'sig', alg: 'ES256' }] });
			case '/authorize': {
				// For the tests in a real browser.
				const as = (sub: string) => {
					const { url: back } = comeBack(url.href, { sub, email: `${sub}@elsewhere.test`, email_verified: true, name: sub });
					return `<a href="${back}">Go on as ${sub}</a>`;
				};
				const no = new URL(url.searchParams.get('redirect_uri')!);
				no.search = new URLSearchParams({ error: 'access_denied', state: url.searchParams.get('state')! }).toString();
				const page = `<h1>Test service</h1><p>${as('ada')}</p><p>${as('bob')}</p><p><a href="${no}">Stop</a></p>`;
				return res.writeHead(200, { 'Content-Type': 'text/html' }).end(page);
			}
			case '/token': {
				let body = '';
				for await (const piece of req) body += piece;
				const form = new URLSearchParams(body);
				const code = JSON.parse(Buffer.from(form.get('code')!, 'base64url').toString()) as Code;
				const challenge = createHash('sha256').update(form.get('code_verifier')!).digest('base64url');
				const fine =
					form.get('client_id') === CLIENT.clientId &&
					form.get('client_secret') === CLIENT.clientSecret &&
					form.get('redirect_uri') === code.redirect &&
					challenge === code.challenge;
				if (!fine) return json({ error: 'invalid_grant' }, 400);
				const now = Math.floor(Date.now() / 1000);
				const claims = { iss: url.origin, aud: CLIENT.clientId, iat: now, exp: now + 300, nonce: code.nonce, ...code.claims };
				const { privateKey } = code.forged ? theirs : ours;
				return json({ access_token: 'none', token_type: 'Bearer', id_token: idToken(privateKey, claims) });
			}
			default:
				return json({}, 404);
		}
	});
	return { url: `http://127.0.0.1:${await listen(server)}`, stop: () => server.close() };
}
