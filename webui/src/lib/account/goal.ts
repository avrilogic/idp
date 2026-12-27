import { visit } from '../api.js';
import type { Program } from '../look/way.js';
import { waitingRequest } from './next.js';

/** The program that waits, and the address that it fills in. */
export interface Goal extends Program {
	email: string;
}

/**
 * The program that sent this browser here, as the server remembers it; the
 * address says nothing about it that could be believed (T13 of the threat
 * model). Null if there is none, or if nobody can tell: the page works without.
 */
export async function waitingProgram(search: string): Promise<Goal | null> {
	const request = waitingUri(search);
	if (!request) return null;
	try {
		const { programId, programName, programIcon, email } = await visit.lookAtRequest({ request });
		return { id: programId, name: programName, icon: programIcon, email };
	} catch {
		return null;
	}
}

/** What is known of it before the server answers: nobody waits, or somebody does. */
export const waits = (search: string): Goal | null | undefined => (waitingUri(search) ? undefined : null);

/** The number of the request that waits. */
export function waitingUri(search: string): string | null {
	const request = waitingRequest(new URLSearchParams(search).get('next'), location.origin);
	return request && new URLSearchParams(request.split('?')[1]).get('request_uri');
}
