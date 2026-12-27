import { factor, log, me, visit } from '../api.js';
import type { Factors } from '../gen/idp/v1/factor_pb.js';
import type { Entry } from '../gen/idp/v1/log_pb.js';
import type { Session } from '../gen/idp/v1/me_pb.js';
import type { Unheard, Visit } from '../gen/idp/v1/visit_pb.js';
import { address } from './photo.js';

/** How many entries the timeline shows. */
const LAST = 10;

/** What several parts of the account page show. Whoever changes something loads it anew. */
export class Overview {
	factors = $state.raw<Factors | null>(null);
	sessions = $state.raw<Session[]>([]);
	visits = $state.raw<Visit[]>([]);
	unheard = $state.raw<Unheard[]>([]);
	entries = $state.raw<Entry[]>([]);
	photo = $state('');

	async load(): Promise<void> {
		const [factors, sessions, visits, own] = await Promise.all([
			factor.getFactors({}),
			me.listSessions({}),
			visit.listVisits({}),
			log.listOwnEntries({})
		]);
		this.factors = factors.factors ?? null;
		this.sessions = sessions.sessions;
		this.visits = visits.visits;
		this.unheard = visits.unheard;
		this.entries = own.entries.slice(0, LAST);
	}

	/** Looks whether all programs know by now where somebody is signed out. */
	async loadUnheard(): Promise<void> {
		this.unheard = (await visit.listVisits({})).unheard;
	}

	async loadPhoto(): Promise<void> {
		this.photo = address((await me.getPhoto({})).photo);
	}
}
