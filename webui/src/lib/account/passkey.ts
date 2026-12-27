// The browser's side of passkeys. Questions and answers are JSON, as the
// backend writes and reads it.

/** Whether this browser can do it at all. */
export function passkeysWork(): boolean {
	return typeof PublicKeyCredential !== 'undefined' && 'parseCreationOptionsFromJSON' in PublicKeyCredential;
}

/** What a browser says when somebody closes its window or waits too long. */
const NOTHING_CHOSEN = 'No passkey was chosen.';

async function ask(what: Promise<Credential | null>, known: string): Promise<string> {
	let answer;
	try {
		answer = await what;
	} catch (err) {
		const name = err instanceof DOMException ? err.name : '';
		if (name === 'NotAllowedError' || name === 'AbortError') throw new Error(NOTHING_CHOSEN, { cause: err });
		if (name === 'InvalidStateError') throw new Error(known, { cause: err });
		throw err;
	}
	if (!answer) throw new Error(NOTHING_CHOSEN);
	return JSON.stringify(answer);
}

/** Lets the person choose a passkey of this site. */
export function usePasskey(options: string): Promise<string> {
	const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(JSON.parse(options));
	return ask(navigator.credentials.get({ publicKey }), NOTHING_CHOSEN);
}

/** Lets the person make a new one. */
export function makePasskey(options: string): Promise<string> {
	const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(JSON.parse(options));
	return ask(navigator.credentials.create({ publicKey }), 'This device has a passkey for your account already.');
}
