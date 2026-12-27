import type { Factors } from '../gen/idp/v1/factor_pb.js';

/** One way to protect the account: there, there but weak, or missing. */
export interface Part {
	name: string;
	state: 'on' | 'low' | 'off';
}
export interface Protection {
	/** One step alone opens the account no more. */
	safe: boolean;
	/** What that means, or what to do. */
	text: string;
	parts: Part[];
	/** What opens the account, e.g. "a passkey". */
	opens: string;
}

/** Fewer recovery codes than this are worth a word. */
const FEW = 3;

export function protection(f: Factors): Protection {
	const app = !!f.appAddedAt;
	const safe = f.passkeys.length > 0 || app;
	const first = f.passwordSetAt ? 'your password' : 'a linked account';
	const both = f.passwordSetAt && f.links.length ? 'your password or a linked account' : first;
	const has = (there: boolean) => (there ? 'on' : 'off');
	const opener = f.passwordSetAt ? 'a password' : f.links[0]?.name;
	return {
		safe,
		text: safe
			? f.passwordSetAt || f.links.length
				? `${both[0]!.toUpperCase()}${both.slice(1)} alone does not open your account.`
				: 'Only your passkeys open your account.'
			: `Add a passkey or an app. Then nobody gets in with ${both} alone.`,
		parts: [
			{ name: 'Passkeys', state: has(f.passkeys.length > 0) },
			{ name: 'Authenticator app', state: has(app) },
			...(f.passwordSetAt ? [{ name: 'Password', state: safe ? 'on' : 'low' } as const] : []),
			{ name: 'Recovery codes', state: f.recoveryCodesLeft >= FEW ? 'on' : f.recoveryCodesLeft ? 'low' : 'off' }
		],
		opens: f.passkeys.length ? 'a passkey' : app ? `${opener} and a code` : (opener ?? '')
	};
}
