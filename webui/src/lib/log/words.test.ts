import { create, type MessageInitShape } from '@bufbuild/protobuf';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'vitest';
import { EntrySchema } from '../gen/idp/v1/log_pb.js';
import { sentence, what } from './words.js';

test('every action of the backend has words', () => {
	const core = new URL('../../../../backend/crates/core/src', import.meta.url).pathname.replace(/^\/(\w:)/, '$1');
	const files = readdirSync(core, { recursive: true, encoding: 'utf8' }).filter((f) => /(?<!tests)\.rs$/.test(f) && !/[\\/]tests[\\/]/.test(f));
	const code = files.map((f) => readFileSync(join(core, f), 'utf8').split('#[cfg(test)]')[0]).join('\n');
	const actions = new Set([...code.matchAll(/"([a-z_]+\.[a-z_]+)"/g)].map((m) => m[1]!));
	expect(actions.size).toBeGreaterThan(40);
	// The core also names two hosts of Google, and what programs may ask for.
	expect([...actions].filter((a) => what(a) === a && !/\.com$|^ssf\.|^access\./.test(a))).toEqual([]);
});

test('a line of the timeline', () => {
	const said = (e: MessageInitShape<typeof EntrySchema>) => sentence(create(EntrySchema, e), 'ada');
	const ada = { case: 'person', value: 'ada' } as const;
	expect(said({ by: ada, action: 'service_session.start', programName: 'Wiki' })).toBe('Signed in to Wiki');
	expect(said({ by: ada, action: 'account.rename', object: 'account:ada' })).toBe('Changed the name');
	const end = { action: 'agent.end', object: 'account:ada' };
	expect(said({ by: ada, ...end })).toBe('Ended a key');
	const bob = { by: { case: 'person', value: 'bob' }, byName: 'Bob' } as const;
	expect(said({ ...bob, action: 'account.suspend', object: 'account:ada' })).toBe('Bob suspended your account');
	expect(said({ ...bob, ...end })).toBe('Bob ended a key of your account');
	expect(said({ by: { case: 'command', value: true }, action: 'account.create', object: 'account:ada' })).toBe('The command line made your account');
	expect(said({ by: { case: 'stranger', value: true }, action: 'session.refuse' })).toMatch(/^Somebody did not get in/);
});
