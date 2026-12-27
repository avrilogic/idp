/**
 * Where to go after signing in: `next` from the address if it is a page of
 * this app, else the start page. Anybody can write an address with a `next`,
 * so another site is refused (T13 of the threat model).
 */
export function afterSignIn(next: string | null, origin: string): string {
	if (!next?.startsWith('/')) return '/';
	// Browsers read //host and /\host as another site; URL reads them the same way.
	const url = URL.parse(next, origin);
	if (url?.origin !== origin || url.pathname === '/signin') return '/';
	return url.pathname + url.search + url.hash;
}

/** What the service answers itself, and not this app: a program that waits, or an app that wants to be connected. */
export function answeredThere(next: string | null, origin: string): string | null {
	const address = afterSignIn(next, origin);
	return ['/oauth/authorize', '/agents/authorize'].includes(URL.parse(address, origin)?.pathname ?? '') ? address : null;
}

/** The request of a program that waits for this person, if `next` is one. */
export function waitingRequest(next: string | null, origin: string): string | null {
	const address = afterSignIn(next, origin);
	return URL.parse(address, origin)?.pathname === '/oauth/authorize' ? address : null;
}
