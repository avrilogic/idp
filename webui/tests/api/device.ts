// What people sign in with, in software: a device with passkeys and an
// authenticator app. Written from the standards, not from the library that the
// backend uses.
import { createHash, createHmac, generateKeyPairSync, randomBytes, sign, type KeyObject } from 'node:crypto';

const sha256 = (data: string | Buffer) => createHash('sha256').update(data).digest();

/** CBOR of what a passkey says: small numbers, bytes, texts and maps (RFC 8949). */
function cbor(value: number | string | Buffer | Map<number | string, unknown>): Buffer {
	const head = (kind: number, n: number) => {
		if (n < 24) return Buffer.from([(kind << 5) | n]);
		return n < 256 ? Buffer.from([(kind << 5) | 24, n]) : Buffer.from([(kind << 5) | 25, n >> 8, n & 255]);
	};
	if (typeof value === 'number') return value < 0 ? head(1, -1 - value) : head(0, value);
	if (typeof value === 'string') return Buffer.concat([head(3, value.length), Buffer.from(value)]);
	if (Buffer.isBuffer(value)) return Buffer.concat([head(2, value.length), value]);
	const entries = [...value].flatMap(([k, v]) => [cbor(k), cbor(v as number)]);
	return Buffer.concat([head(5, value.size), ...entries]);
}

/** What a device may do otherwise than it should. */
interface Odd {
	/** The page that asks, if it is not the right one. */
	origin?: string;
	/** Nobody showed a finger, a face or a PIN. */
	unverified?: boolean;
}

/** One passkey of one site. */
export class Device {
	private keys: { publicKey: KeyObject; privateKey: KeyObject } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
	private id = randomBytes(32);
	private owner = '';
	private uses = 0;

	constructor(readonly origin: string) {}

	private says(type: string, challenge: string, odd: Odd) {
		const client = { type, challenge, origin: odd.origin ?? this.origin, crossOrigin: false };
		return Buffer.from(JSON.stringify(client));
	}

	/** For which site, what the person did, and how often it was used. */
	private data(odd: Odd, flags = 0) {
		const count = Buffer.alloc(4);
		count.writeUInt32BE(++this.uses);
		const site = sha256(new URL(odd.origin ?? this.origin).hostname);
		return Buffer.concat([site, Buffer.from([flags | (odd.unverified ? 0b001 : 0b101)]), count]);
	}

	private answer(response: Record<string, string>) {
		const id = this.id.toString('base64url');
		return JSON.stringify({ id, rawId: id, type: 'public-key', response, clientExtensionResults: {} });
	}

	/** Becomes a new passkey (navigator.credentials.create). */
	create(options: string, odd: Odd = {}): string {
		const asked = JSON.parse(options);
		this.owner = asked.user.id;
		const { x, y } = this.keys.publicKey.export({ format: 'jwk' });
		const key = new Map<number, unknown>([
			[1, 2], // an elliptic curve
			[3, -7], // ES256
			[-1, 1], // P-256
			[-2, Buffer.from(x!, 'base64url')],
			[-3, Buffer.from(y!, 'base64url')]
		]);
		const authData = Buffer.concat([
			this.data(odd, 0b0100_0000),
			Buffer.alloc(16), // no word about the model
			Buffer.from([0, this.id.length]),
			this.id,
			cbor(key)
		]);
		const attestation = new Map<string, unknown>([
			['fmt', 'none'],
			['attStmt', new Map()],
			['authData', authData]
		]);
		return this.answer({
			clientDataJSON: this.says('webauthn.create', asked.challenge, odd).toString('base64url'),
			attestationObject: cbor(attestation).toString('base64url')
		});
	}

	/** Answers who it is (navigator.credentials.get). */
	get(options: string, odd: Odd = {}): string {
		const client = this.says('webauthn.get', JSON.parse(options).challenge, odd);
		const authData = this.data(odd);
		const signature = sign('sha256', Buffer.concat([authData, sha256(client)]), this.keys.privateKey);
		return this.answer({
			clientDataJSON: client.toString('base64url'),
			authenticatorData: authData.toString('base64url'),
			signature: signature.toString('base64url'),
			userHandle: this.owner
		});
	}
}

/** What an authenticator app shows for a seed, some steps of 30 s from now (RFC 6238). */
export function appCode(secret: string, later = 0): string {
	const letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
	const bits = [...secret].map((c) => letters.indexOf(c).toString(2).padStart(5, '0')).join('');
	const seed = Buffer.from(bits.match(/.{8}/g)!.map((b) => parseInt(b, 2)));
	const step = Buffer.alloc(8);
	step.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + later));
	const mac = createHmac('sha1', seed).update(step).digest();
	const number = mac.readUInt32BE(mac.at(-1)! & 15) & 0x7fffffff;
	return String(number % 1_000_000).padStart(6, '0');
}
