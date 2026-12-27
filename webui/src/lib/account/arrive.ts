import { goto } from '$app/navigation';
import { match } from '$app/paths';
import { page } from '$app/state';
import { signIn } from '../api.js';
import { session } from '../session.svelte.js';
import { afterSignIn, answeredThere } from './next.js';

/** The browser is signed in: goes on to where the person wanted to go (`?next=…`). */
export async function arrive(search = page.url.search): Promise<void> {
	session.me = null; // it may have been somebody else's
	const wanted = new URLSearchParams(search).get('next');
	const request = answeredThere(wanted, location.origin);
	if (request) {
		// The service answers it, not this app. The buttons stay off until the
		// browser has gone.
		location.assign(request);
		return new Promise(() => {});
	}
	const next = afterSignIn(wanted, location.origin);
	await goto((await match(next)) ? next : '/');
}

/** Signs in with the password that somebody has just chosen; what else the account wants, the sign-in page asks. */
export async function arriveWith(email: string, password: string): Promise<void> {
	const { attempt } = await signIn.beginAttempt({});
	const { missing } = await signIn.tryPassword({ attempt, email, password });
	if (missing) await goto('/signin' + page.url.search);
	else await arrive();
}
