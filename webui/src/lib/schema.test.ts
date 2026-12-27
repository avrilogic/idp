import { safeParse, type GenericSchema } from 'valibot';
import { describe, expect, it } from 'vitest';
import { newPassword, signIn } from './account/schema.js';
import { email } from './schema.js';

const says = (schema: GenericSchema, input: unknown) => safeParse(schema, input).issues?.map((i) => i.message) ?? [];

describe('an e-mail address', () => {
	it('may be one of a local network', () => {
		expect(says(email, 'me@localhost')).toEqual([]);
		expect(safeParse(email, ' me@example.test ').output).toBe('me@example.test');
	});
	it('gets one sentence about what is wrong first', () => {
		expect(says(email, '')[0]).toBe('The e-mail address is missing.');
		expect(says(email, 'me')).toEqual(['Enter a valid e-mail address.']);
	});
});

it('signing in needs both fields and measures no password', () => {
	expect(says(signIn, { email: 'me@example.test', password: 'x' })).toEqual([]);
	expect(says(signIn, { email: 'me@example.test', password: '' })).toEqual(['The password is missing.']);
});

it('a new password has 15 characters at least', () => {
	expect(says(newPassword, { password: 'fourteen chars' })).toEqual(['The password must have at least 15 characters.']);
	expect(says(newPassword, { password: 'seven red lamps' })).toEqual([]);
});
