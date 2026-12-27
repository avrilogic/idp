import { create } from '@bufbuild/protobuf';
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { safeParse } from 'valibot';
import { expect, it } from 'vitest';
import { OutpostSchema } from '../gen/idp/v1/outpost_pb.js';
import { noHost, stateOf } from './outposts.js';
import { newHost } from './schema.js';

it('says how an outpost is', () => {
	const now = new Date('2026-12-26T12:00:00Z');
	const ago = (minutes: number) => timestampFromDate(new Date(now.getTime() - minutes * 60_000));
	const said = (o: object) => stateOf(create(OutpostSchema, o), now);
	expect(said({ lineEndsAt: ago(-10) })).toMatchObject({ tone: 'todo', text: expect.stringContaining('its line works until') });
	expect(said({})).toMatchObject({ tone: 'todo', text: 'Has not joined, and its line is over' });
	expect(said({ joinedAt: ago(0) }).tone).toBe('good');
	expect(said({ joinedAt: ago(90), askedAt: ago(2) })).toEqual({ tone: 'good', text: 'Connected' });
	expect(said({ joinedAt: ago(90), askedAt: ago(5) })).toMatchObject({ tone: 'todo', text: expect.stringContaining('Not heard of since') });
});

it('a host', () => {
	const says = (f: object) => safeParse(newHost, { ...noHost, name: 'Wiki', host: 'wiki.example.org', ...f }).issues?.map((i) => i.message) ?? [];
	expect(says({})).toEqual([]);
	expect(says({ host: 'https://wiki.example.org', free: '/health\n/api/*\n', user: 'Remote-User' })).toEqual([]);
	for (const free of ['health', '/*', '/a*', '/a?b', '/a b', '/a;b']) expect(says({ free }), free).toHaveLength(1);
	expect(says({ host: 'http://wiki.example.org' })).toHaveLength(1);
	expect(says({ user: 'Remote_User' })).toHaveLength(1);
});
