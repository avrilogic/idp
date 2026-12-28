import { create } from '@bufbuild/protobuf';
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { expect, it } from 'vitest';
import { NotificationKind as Kind, NotificationSchema } from '../gen/idp/v1/notification_pb.js';
import { byDay } from './days.js';

const now = new Date(2026, 5, 12, 15);
const news = (title: string, hours: number, kind = Kind.KEYS, read = false) =>
	create(NotificationSchema, { title, kind, read, at: timestampFromDate(new Date(now.getTime() - hours * 3_600_000)) });

it('puts together what came again and again on one day', () => {
	const all = [
		news('A key has a new secret', 1),
		news('New browser', 2, Kind.SIGN_IN),
		news('A key has a new secret', 3),
		news('New browser', 4, Kind.SIGN_IN),
		news('A key has a new secret', 5, Kind.KEYS, true),
		news('A key has a new secret', 20)
	];
	const days = byDay(all, now).map((d) => [d.day, d.all.map((same) => [same[0].title, same.length])]);
	expect(days).toEqual([
		[
			'Today',
			[
				['A key has a new secret', 2],
				// Each is another browser, and one may be a stranger.
				['New browser', 1],
				['New browser', 1],
				['A key has a new secret', 1]
			]
		],
		['Yesterday', [['A key has a new secret', 1]]]
	]);
});
