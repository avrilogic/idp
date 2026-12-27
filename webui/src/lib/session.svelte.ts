import { me } from './api.js';
import type { Me } from './gen/idp/v1/me_pb.js';

/** Who is signed in; null until it is loaded and after signing out. */
class Session {
	me = $state<Me | null>(null);

	async load() {
		this.me = (await me.getMe({})).me ?? null;
	}
}

export const session = new Session();
