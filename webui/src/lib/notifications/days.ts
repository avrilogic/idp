// The list, day by day.
import { timestampDate } from '@bufbuild/protobuf/wkt';
import { dayOf } from '../format.js';
import { NotificationKind as Kind, type Notification } from '../gen/idp/v1/notification_pb.js';

/** The same thing again and again on one day, the newest first. */
export type Same = [Notification, ...Notification[]];

/** Of these it matters which browser it was, or what exactly has changed. */
const alone = [Kind.ACCOUNT, Kind.SIGN_IN, Kind.MACHINE];

export function byDay(entries: Notification[], now = new Date()): { day: string; all: Same[] }[] {
	const days: { day: string; all: Same[] }[] = [];
	for (const e of entries) {
		const name = dayOf(timestampDate(e.at!), now);
		let day = days.at(-1);
		if (day?.day !== name) days.push((day = { day: name, all: [] }));
		const like = alone.includes(e.kind) ? undefined : day.all.find(([one]) => one.kind === e.kind && one.title === e.title && one.read === e.read);
		if (like) like.push(e);
		else day.all.push([e]);
	}
	return days;
}
