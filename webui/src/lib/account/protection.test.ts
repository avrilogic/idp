import { create, type MessageInitShape } from '@bufbuild/protobuf';
import { timestampNow } from '@bufbuild/protobuf/wkt';
import { expect, it } from 'vitest';
import { FactorsSchema } from '../gen/idp/v1/factor_pb.js';
import { protection } from './protection.js';

const of = (f: MessageInitShape<typeof FactorsSchema>) => protection(create(FactorsSchema, f));
const states = (p: ReturnType<typeof of>) => p.parts.map((part) => part.state);
const now = timestampNow();

it('never says safe with a password alone', () => {
	const p = of({ passwordSetAt: now });
	expect(p.safe).toBe(false);
	expect(p.text).toBe('Add a passkey or an app. Then nobody gets in with your password alone.');
	expect(p.opens).toBe('a password');
	expect(states(p)).toEqual(['off', 'off', 'low', 'off']);
});

it('is safe with a second step', () => {
	const p = of({ passwordSetAt: now, appAddedAt: now, recoveryCodesLeft: 2, links: [{ name: 'Google' }] });
	expect(p.safe).toBe(true);
	expect(p.text).toBe('Your password or a linked account alone does not open your account.');
	expect(p.opens).toBe('a password and a code');
	expect(states(p)).toEqual(['off', 'on', 'on', 'low']);
});

it('knows accounts without a password', () => {
	expect(of({ passkeys: [{ id: '1' }], recoveryCodesLeft: 10 })).toMatchObject({
		text: 'Only your passkeys open your account.',
		opens: 'a passkey',
		parts: [{ state: 'on' }, { state: 'off' }, { name: 'Recovery codes', state: 'on' }]
	});
	expect(of({ links: [{ name: 'Google' }] })).toMatchObject({ safe: false, opens: 'Google' });
});
