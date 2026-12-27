import { timestampDate, type Timestamp } from '@bufbuild/protobuf/wkt';

const dateTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });

/** A point in time in the reader's zone; empty if there is none. */
export function when(t: Timestamp | undefined): string {
	return t ? dateTime.format(timestampDate(t)) : '';
}

const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' });
const day = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' });
const month = new Intl.DateTimeFormat(undefined, { month: 'short', year: 'numeric' });
const date = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });

const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
/** Whole days between two points in time, as the calendar counts them. */
const daysAgo = (at: Date, now: Date) => Math.round((midnight(now) - midnight(at)) / 86_400_000);

/** As short as it can be: the time today, "yesterday", a day, a month. */
export function short(at: Date, now = new Date()): string {
	const days = daysAgo(at, now);
	if (days <= 0) return clock.format(at);
	if (days === 1) return 'yesterday';
	return days < 330 ? day.format(at) : month.format(at);
}

/** A day, near ones in words. */
export function dayOf(at: Date, now = new Date()): string {
	const days = daysAgo(at, now);
	return days <= 0 ? 'Today' : days === 1 ? 'Yesterday' : days < 330 ? day.format(at) : date.format(at);
}
export const timeOf = (at: Date): string => clock.format(at);
/** Day and time: "Today, 09:12". */
export const dayAndTime = (at: Date, now = new Date()): string => `${dayOf(at, now)}, ${timeOf(at)}`;

/** A day; empty if there is none. */
export const onDay = (t: Timestamp | undefined): string => (t ? date.format(timestampDate(t)) : '');
