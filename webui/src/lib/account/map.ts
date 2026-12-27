import { timestampDate, type Timestamp } from '@bufbuild/protobuf/wkt';
import type { Session } from '../gen/idp/v1/me_pb.js';
import type { Visit } from '../gen/idp/v1/visit_pb.js';
import type { Program } from '../look/way.js';

/** More would not be a map any more; the list has them all. */
export const MOST_LINES = 5;
export const MOST_STATIONS = 8;

export interface Line {
	session: Session;
	/** The last station of the line, by its place; -1 if it has none. */
	end: number;
}
export interface Station {
	program: Program;
	/** When somebody last signed in there, on any line. */
	last: Date;
}
export interface Stop {
	since: Date;
	/** Whether the next line stops here, too. */
	joined: boolean;
}
export interface Plan {
	lines: Line[];
	stations: Station[];
	/** By line, then by station; null where the line does not stop. */
	stops: (Stop | null)[][];
	/** What did not fit. */
	missing: { lines: number; stations: number };
}

const time = (t?: Timestamp) => (t ? timestampDate(t).getTime() : 0);

/**
 * The map: every browser is a line, every program a station. This browser comes
 * first, then those used last. Of the programs the last used are shown, and
 * those of many browsers first, so that lines end early.
 */
export function plan(sessions: Session[], visits: Visit[]): Plan {
	const sorted = [...sessions].sort((a, b) => Number(b.current) - Number(a.current) || time(b.usedAt) - time(a.usedAt));
	const shown = sorted.slice(0, MOST_LINES);
	const row = new Map(shown.map((s, i) => [s.id, i]));

	const programs = new Map<string, Station & { on: number }>();
	for (const v of visits) {
		if (!row.has(v.sessionId)) continue;
		const at = timestampDate(v.signedInAt!);
		const known = programs.get(v.programId);
		const program = { id: v.programId, name: v.programName, icon: v.programIcon };
		if (!known) programs.set(v.programId, { program, last: at, on: 1 });
		else Object.assign(known, { on: known.on + 1, last: at > known.last ? at : known.last });
	}
	const latest = (a: Station, b: Station) => b.last.getTime() - a.last.getTime();
	const stations = [...programs.values()]
		.sort(latest)
		.slice(0, MOST_STATIONS)
		.sort((a, b) => b.on - a.on || latest(a, b));
	const column = new Map(stations.map((s, i) => [s.program.id, i]));

	const stops: Plan['stops'] = shown.map(() => stations.map(() => null));
	for (const v of visits) {
		const [i, j] = [row.get(v.sessionId), column.get(v.programId)];
		if (i !== undefined && j !== undefined) stops[i]![j] = { since: timestampDate(v.signedInAt!), joined: false };
	}
	stops.forEach((line, i) => line.forEach((stop, j) => stop && (stop.joined = !!stops[i + 1]?.[j])));

	return {
		lines: shown.map((session, i) => ({ session, end: stops[i]!.findLastIndex(Boolean) })),
		stations: stations.map(({ program, last }) => ({ program, last })),
		stops,
		missing: {
			lines: sessions.length - shown.length,
			stations: new Set(visits.map((v) => v.programId)).size - stations.length
		}
	};
}
