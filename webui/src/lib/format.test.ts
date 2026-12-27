import { expect, test } from 'vitest';
import { dayAndTime, short } from './format.js';

const now = new Date(2026, 11, 25, 0, 30);
const clock = (at: Date) => new Intl.DateTimeFormat(undefined, { timeStyle: 'short' }).format(at);

test('near points in time in words, counted by the calendar', () => {
	const today = new Date(2026, 11, 25, 0, 5);
	const yesterday = new Date(2026, 11, 24, 23, 55);
	expect([short(today, now), dayAndTime(today, now)]).toEqual([clock(today), `Today, ${clock(today)}`]);
	expect([short(yesterday, now), dayAndTime(yesterday, now)]).toEqual(['yesterday', `Yesterday, ${clock(yesterday)}`]);
});

test('far ones as a day, and with the year when it could be another', () => {
	expect(short(new Date(2026, 9, 3), now)).not.toContain('2026');
	expect(short(new Date(2025, 9, 3), now)).toContain('2025');
	expect(dayAndTime(new Date(2025, 9, 3), now)).toContain('2025');
});
