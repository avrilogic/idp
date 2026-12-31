// The programs of somebody, and what each of them says about its news. Nothing
// is kept: the programs are asked each time somebody looks
// (docu/notifications.md).
import { Code, ConnectError } from '@connectrpc/connect';
import type { Address } from '../gen/idp/v1/address_pb.js';
import type { ProgramWays } from '../gen/idp/v1/channel_pb.js';
import type { OwnProgram } from '../gen/idp/v1/notification_pb.js';
import { WaysPreset } from '../gen/idp/v1/ways_pb.js';
import type { Part } from './WaysForm.svelte';
import { presetNames } from './kinds.js';

/** What a program said, or why it says nothing. */
export type Said =
	| { is: 'asked' }
	| { is: 'there'; ways: ProgramWays; link: string }
	| { is: 'away' }
	/** Its settings are on its own pages only. */
	| { is: 'own' }
	/** Nobody there belongs to this account. */
	| { is: 'nobody' };

/** What is known before it is asked. */
export const before = (p: OwnProgram): Said => (!p.canBeAsked ? { is: 'own' } : p.there ? { is: 'asked' } : { is: 'away' });

/** What it means if a program does not answer; undefined: something else is wrong. */
export function silent(err: unknown): Said | undefined {
	const { code } = ConnectError.from(err);
	if (code === Code.Unavailable) return { is: 'away' };
	if (code === Code.NotFound) return { is: 'nobody' };
	return undefined;
}

/** The same in a few words, beside its name. */
export function label(said: Said): string {
	switch (said.is) {
		case 'asked':
			return 'Asking …';
		case 'there':
			return presetNames[said.ways.preset];
		case 'away':
			return 'Not reached';
		case 'own':
			return 'Has its own settings only';
		case 'nobody':
			return 'No account there yet';
	}
}

/** Its kinds under their headings, in the order of the program. */
export function partsOf(ways: ProgramWays): Part[] {
	const parts: Part[] = [];
	for (const { kind: id, name, text, heading, listed, mail, mails, push } of ways.ways) {
		const title = heading || 'What it tells you';
		let part = parts.find((p) => p.title === title);
		if (!part) parts.push((part = { id: `part-${parts.length}`, title, lines: [] }));
		part.lines.push({ id, name, text, listed, mail, mails, push });
	}
	return parts;
}

/** How many devices show its news. They are signed up there, not here. */
export function devicesOf(name: string, devices: number) {
	if (!devices) return `None of your devices shows news of ${name} yet.`;
	return devices === 1 ? `One of your devices shows news of ${name}.` : `${devices} of your devices show news of ${name}.`;
}

const and = new Intl.ListFormat('en', { type: 'conjunction' });
export const list = (names: string[]) => and.format(names);

/** The address that a program knows. */
export const knownBy = ({ addressId }: OwnProgram, addresses: Address[]) =>
	addresses.find((a) => a.id === addressId)?.id ?? addresses.find((a) => a.primary)?.id ?? '';

/** What is asked before one address is used for everything. */
export function beforeEverywhere(email: string, programs: OwnProgram[]) {
	const names = (take: boolean) => programs.filter((p) => p.takesAddress === take).map((p) => p.name);
	const [follow, stay] = [names(true), names(false)];
	return [
		`Mails of idp go to ${email}, and ${list(follow)} ${follow.length === 1 ? 'knows' : 'know'} you by it.`,
		stay.length ? `${list(stay)} ${stay.length === 1 ? 'takes' : 'take'} no other address from here and ${stay.length === 1 ? 'stays' : 'stay'} as before.` : '',
		'All your addresses are told.'
	]
		.filter(Boolean)
		.join(' ');
}

export interface Place {
	name: string;
	said: Said;
}

/** What is asked before everything becomes quiet. idp itself is always reached. */
export function beforeQuiet(idp: WaysPreset, programs: Place[]) {
	const there = programs.filter((p) => p.said.is === 'there');
	const away = programs.filter((p) => p.said.is === 'away').map((p) => p.name);
	const own = [
		...(idp === WaysPreset.OWN ? ['idp'] : []),
		...there.filter((p) => p.said.is === 'there' && p.said.ways.preset === WaysPreset.OWN).map((p) => p.name)
	];
	return [
		`This goes to ${list(['idp', ...there.map((p) => p.name)])}.`,
		own.length ? `Your own choice in ${list(own)} is replaced.` : '',
		away.length ? `${list(away)} ${away.length === 1 ? 'is' : 'are'} not reached and ${away.length === 1 ? 'stays' : 'stay'} as before.` : ''
	]
		.filter(Boolean)
		.join(' ');
}

/** And after it: where it was done, and where not. */
export function afterQuiet(done: string[], missed: string[]) {
	const where = done.length ? `Done in ${list(done)}.` : 'Nothing was changed.';
	return missed.length ? `${where} ${list(missed)} ${missed.length === 1 ? 'was' : 'were'} not reached and ${missed.length === 1 ? 'stays' : 'stay'} as before.` : where;
}
