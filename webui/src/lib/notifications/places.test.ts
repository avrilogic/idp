import { create } from '@bufbuild/protobuf';
import { Code, ConnectError } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { ProgramWaysSchema } from '../gen/idp/v1/channel_pb.js';
import { OwnProgramSchema } from '../gen/idp/v1/notification_pb.js';
import { MailWay, WaysPreset } from '../gen/idp/v1/ways_pb.js';
import { afterQuiet, before, beforeEverywhere, beforeQuiet, devicesOf, label, partsOf, silent, type Place } from './places.js';

const there = (name: string, preset: WaysPreset): Place => ({ name, said: { is: 'there', ways: create(ProgramWaysSchema, { preset }), link: '' } });
const away = (name: string): Place => ({ name, said: { is: 'away' } });

it('says how a program is', () => {
	const said = (canBeAsked: boolean, isThere: boolean) => label(before(create(OwnProgramSchema, { canBeAsked, there: isThere })));
	expect([said(true, true), said(true, false), said(false, false)]).toEqual(['Asking …', 'Not reached', 'Has its own settings only']);
	expect(silent(new ConnectError('x', Code.Unavailable))).toEqual({ is: 'away' });
	expect(silent(new ConnectError('x', Code.NotFound))).toEqual({ is: 'nobody' });
	expect(silent(new ConnectError('x', Code.FailedPrecondition))).toBeUndefined();
	expect(label(there('x', WaysPreset.QUIET).said)).toBe('Only what is urgent');
});

it('puts kinds under their headings', () => {
	const way = (kind: string, heading: string) => ({ kind, name: kind, heading, mail: MailWay.DAILY, mails: [MailWay.DAILY] });
	const ways = create(ProgramWaysSchema, { ways: [way('a', ''), way('b', 'Orders'), way('c', '')] });
	expect(partsOf(ways).map((p) => [p.title, p.lines.map((l) => l.id)])).toEqual([
		['What it tells you', ['a', 'c']],
		['Orders', ['b']]
	]);
});

it('says what one address for everything means', () => {
	const program = (name: string, takesAddress: boolean) => create(OwnProgramSchema, { name, takesAddress });
	expect(beforeEverywhere('ada@example.org', [program('Digest', false), program('Field Notes', true)])).toBe(
		'Mails of idp go to ada@example.org, and Field Notes knows you by it. Digest takes no other address from here and stays as before. All your addresses are told.'
	);
	expect(beforeEverywhere('ada@example.org', [program('Digest', true), program('Wiki', true)])).toBe(
		'Mails of idp go to ada@example.org, and Digest and Wiki know you by it. All your addresses are told.'
	);
});

it('says how many devices there are', () => {
	expect([0, 1, 3].map((n) => devicesOf('Wiki', n))).toEqual([
		'None of your devices shows news of Wiki yet.',
		'One of your devices shows news of Wiki.',
		'3 of your devices show news of Wiki.'
	]);
});

it('says what becomes quiet, and what was not reached', () => {
	const programs = [there('Field Notes', WaysPreset.OWN), there('Wiki', WaysPreset.ALL), away('Digest'), { name: 'Shop', said: { is: 'own' } } as Place];
	expect(beforeQuiet(WaysPreset.QUIET, programs)).toBe(
		'This goes to idp, Field Notes, and Wiki. Your own choice in Field Notes is replaced. Digest is not reached and stays as before.'
	);
	expect(beforeQuiet(WaysPreset.QUIET, [])).toBe('This goes to idp.');
	expect(afterQuiet(['idp', 'Wiki'], ['Digest'])).toBe('Done in idp and Wiki. Digest was not reached and stays as before.');
	expect(afterQuiet(['idp'], [])).toBe('Done in idp.');
	expect(afterQuiet([], ['A', 'B'])).toBe('Nothing was changed. A and B were not reached and stay as before.');
});
