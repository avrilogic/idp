/**
 * Another service says who somebody is: the browser goes there and comes back
 * to /upstream/callback. What it went for is kept in this tab meanwhile.
 */
export interface Trip {
	/** `confirm` happens in a window of its own; the page behind it waits. */
	for: 'sign in' | 'link' | 'confirm';
	/** The part after ? of the page it left: where to go in the end. */
	search?: string;
	/** Of the invitation that is to be answered. */
	invitation?: string;
}

/** What the window tells the page that opened it. */
export interface Answer {
	/** Which attempt it was. */
	attempt: string;
	error?: string;
	/** What the account wants more. */
	missing?: { app: boolean; passkey: boolean };
}

/** Where windows and pages hear each other. */
export const TRIPS = 'idp trips';

const key = (state: string) => `trip ${state}`;

function pack(address: string, trip: Trip, bag: Storage) {
	bag.setItem(key(new URL(address).searchParams.get('state') ?? ''), JSON.stringify(trip));
}

/** Leaves this page. It goes on only for somebody who comes back with the browser's button. */
export function leave(address: string, trip: Trip): Promise<void> {
	pack(address, trip, sessionStorage);
	location.assign(address);
	return new Promise((back) => addEventListener('pageshow', () => back(), { once: true }));
}

/** Does the same in a window of its own, so that nothing typed here is lost. */
export async function leaveInWindow(ask: () => Promise<string>): Promise<void> {
	// Before asking: later the browser would not know that somebody clicked.
	const other = window.open('about:blank', '_blank', 'popup,width=520,height=720');
	if (!other) throw new Error('Your browser did not open the window. Allow it for this page and try again.');
	try {
		const address = await ask();
		pack(address, { for: 'confirm' }, other.sessionStorage);
		other.location.href = address;
	} catch (err) {
		other.close();
		throw err;
	}
}

/** What the browser was away for. */
export function unpack(state: string): Trip {
	const kept = sessionStorage.getItem(key(state));
	sessionStorage.removeItem(key(state));
	return kept ? (JSON.parse(kept) as Trip) : { for: 'sign in' };
}
