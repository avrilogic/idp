import { redirect } from '@sveltejs/kit';

// The account page is all there is so far.
export function load() {
	redirect(307, '/account');
}
