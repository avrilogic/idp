import { create } from '@bufbuild/protobuf';
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { expect, it } from 'vitest';
import { SessionSchema } from '../gen/idp/v1/me_pb.js';
import { VisitSchema } from '../gen/idp/v1/visit_pb.js';
import { MOST_LINES, MOST_STATIONS, plan } from './map.js';

const at = (hour: number) => timestampFromDate(new Date(Date.UTC(2026, 11, 25, hour)));
const browser = (id: string, hour: number, current = false) => create(SessionSchema, { id, usedAt: at(hour), current });
const visit = (sessionId: string, programId: string, hour: number) =>
	create(VisitSchema, { sessionId, programId, programName: programId.toUpperCase(), signedInAt: at(hour) });

it('shows one browser with one program as one line', () => {
	const map = plan([browser('a', 9, true)], [visit('a', 'wiki', 8)]);
	expect(map.lines.map((l) => l.end)).toEqual([0]);
	expect(map.stops[0]![0]).toEqual({ since: new Date('2026-12-25T08:00:00Z'), joined: false });
	expect(map.missing).toEqual({ lines: 0, stations: 0 });
});

it('puts this browser and the programs of many browsers first, and joins neighbours', () => {
	const sessions = [browser('phone', 12), browser('here', 9, true), browser('tablet', 10)];
	const visits = [visit('phone', 'wiki', 7), visit('here', 'wiki', 8), visit('here', 'notes', 9), visit('here', 'games', 5), visit('tablet', 'games', 6)];
	const map = plan(sessions, visits);
	expect(map.lines.map((l) => [l.session.id, l.end])).toEqual([
		['here', 2],
		['phone', 0],
		['tablet', 1]
	]);
	expect(map.stations.map((s) => s.program.name)).toEqual(['WIKI', 'GAMES', 'NOTES']);
	// The phone lies between the two that play: they are not joined.
	expect(map.stops.map((line) => line.map((s) => s?.joined))).toEqual([
		[true, false, false],
		[false, undefined, undefined],
		[undefined, false, undefined]
	]);
});

it('says how many of nine browsers and ten programs are missing', () => {
	const sessions = Array.from({ length: 9 }, (_, i) => browser(`b${i}`, i));
	const visits = [...Array.from({ length: 9 }, (_, i) => visit('b8', `p${i}`, i)), visit('b0', 'old', 1)];
	const map = plan(sessions, visits);
	expect(map.lines).toHaveLength(MOST_LINES);
	expect(map.lines[0]!.session.id).toBe('b8');
	expect(map.stations).toHaveLength(MOST_STATIONS);
	expect(map.stations.map((s) => s.program.id)).not.toContain('p0');
	expect(map.missing).toEqual({ lines: 4, stations: 2 });
});

it('keeps a browser without programs, as a line that ends at once', () => {
	expect(plan([browser('a', 9, true)], [])).toEqual({
		lines: [expect.objectContaining({ end: -1 })],
		stations: [],
		stops: [[]],
		missing: { lines: 0, stations: 0 }
	});
});
