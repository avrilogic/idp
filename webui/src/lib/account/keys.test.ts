import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { create, type MessageInitShape } from '@bufbuild/protobuf';
import { safeParse } from 'valibot';
import { describe, expect, it } from 'vitest';
import { KeyActionSchema, KeySchema } from '../gen/idp/v1/agent_pb.js';
import { Level } from '../gen/idp/v1/rights_pb.js';
import { about, actionsOf, fromLimits, lastUsed, levelOf, programsOf, spansFor, split, toLimits, untilOf, withActions, withLevel, words } from './keys.js';
import { key as schema } from './schema.js';

const action = (name: string, level: Level) => create(KeyActionSchema, { name, title: name, level, mine: true });
const actions = [action('page.read', Level.READ), action('page.edit', Level.CHANGE), action('people.manage', Level.MANAGE)];
const key = (k: MessageInitShape<typeof KeySchema>) => create(KeySchema, k);

describe('what a form holds', () => {
	it('is what the server gets, and back', () => {
		let may = withLevel([], 'notes', 'read');
		may = withLevel(may, 'notes-2', 'some');
		may = withActions(may, 'notes-2', ['page.edit']);
		may = withActions(withLevel(may, 'notes', 'change'), 'notes', ['people.manage']);
		expect(programsOf(may)).toEqual(['notes', 'notes-2']);
		expect([levelOf(may, 'notes'), actionsOf(may, 'notes')]).toEqual(['change', ['people.manage']]);
		const limits = toLimits(may);
		expect(limits).toEqual([
			{ programId: 'notes', level: Level.CHANGE, actions: ['people.manage'] },
			{ programId: 'notes-2', level: Level.UNSPECIFIED, actions: ['page.edit'] }
		]);
		expect(toLimits(fromLimits(key({ limits }).limits))).toEqual(limits);
		expect(programsOf(withLevel(may, 'notes'))).toEqual(['notes-2']);
	});

	it('splits what a level covers from the rest', () => {
		const names = (all: { name: string }[]) => all.map((a) => a.name);
		const { covered, beside } = split(actions, 'change');
		expect([names(covered), names(beside)]).toEqual([['page.read', 'page.edit'], ['people.manage']]);
		expect(names(split(actions, 'some').beside)).toHaveLength(3);
	});

	it('is refused early', () => {
		const day = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 10);
		const right = { name: 'claude', agent: true, app: false, until: '90', day: '', may: ['notes @read'] };
		for (const [odd, fine] of [
			[{}, true],
			[{ name: '' }, false],
			[{ may: [] }, false],
			[{ may: ['notes @some'] }, false],
			[{ may: ['notes @some', 'notes page.edit'] }, true],
			[{ until: 'date' }, false],
			[{ until: 'date', day: day(-2) }, false],
			[{ until: 'date', day: day(30) }, true],
			[{ until: 'date', day: day(400) }, true],
			[{ until: 'never' }, true],
			[{ until: 'date', day: day(400), app: true }, false]
		] as const) {
			expect(safeParse(schema, { ...right, ...odd }).success, JSON.stringify(odd)).toBe(fine);
		}
	});
});

describe('how long', () => {
	it('has an end for an app, always', () => {
		const names = (app: boolean) => spansFor(app).map(([value]) => value);
		expect(names(true)).not.toContain('never');
		expect(names(false)).toContain('never');
		const before = timestampFromDate(new Date('2027-03-01'));
		expect(untilOf({ until: 'same', day: '' }, before)).toBe(before);
		expect(untilOf({ until: 'never', day: '' })).toBeUndefined();
	});
});

describe('a key in words', () => {
	it('says what it may do and whether it is used', () => {
		expect(words({ level: Level.READ, actions: ['people.manage'] }, actions)).toBe('look, and “people.manage”');
		expect(words({ level: Level.UNSPECIFIED, actions: ['a', 'b', 'c'] })).toBe('3 chosen things');
		const used = timestampFromDate(new Date('2026-01-02T12:00:00'));
		const k = key({ app: 'app.example', limits: [{ programId: 'notes', level: Level.CHANGE, usedAt: used }, { programId: 'gone', level: Level.READ }] });
		expect(lastUsed(k)).toEqual(new Date('2026-01-02T12:00:00'));
		const said = about(k, new Map([['notes', { name: 'Field Notes', actions }]]));
		expect(said).toMatch(/^An app, from app\.example\. Field Notes: look and change\. gone: only look\. No end\. Last used /);
		expect(about(key({}), new Map())).toBe('It has no program any more. No end. Not used yet');
	});
});
