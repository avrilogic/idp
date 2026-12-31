// What news is about, and how it can come. The backend has the rules
// (backend/crates/core/src/notification/ways.rs), this has the words.
import type { Component } from 'svelte';
import ArchiveX from '@lucide/svelte/icons/archive-x';
import AppWindow from '@lucide/svelte/icons/app-window';
import Bell from '@lucide/svelte/icons/bell';
import Hand from '@lucide/svelte/icons/hand';
import KeyRound from '@lucide/svelte/icons/key-round';
import MessageCircle from '@lucide/svelte/icons/message-circle';
import Server from '@lucide/svelte/icons/server';
import ShieldAlert from '@lucide/svelte/icons/shield-exclamation-point';
import UserRound from '@lucide/svelte/icons/user-round';
import { NotificationKind as Kind } from '../gen/idp/v1/notification_pb.js';
import { MailWay, WaysPreset } from '../gen/idp/v1/ways_pb.js';

interface Look {
	icon: Component;
	/** Somebody should look at it. */
	urgent?: boolean;
	/** For the choice; what always comes has none. */
	name?: string;
	text?: string;
}

const looks: Record<Kind, Look> = {
	[Kind.UNSPECIFIED]: { icon: Bell },
	[Kind.ACCOUNT]: { icon: UserRound },
	[Kind.SIGN_IN]: { icon: AppWindow, urgent: true },
	[Kind.MACHINE]: { icon: ShieldAlert, urgent: true },
	[Kind.KEYS]: { icon: KeyRound, name: 'Keys and apps', text: 'A key was made, may do more or has a new secret; an app was connected' },
	[Kind.ASKS]: { icon: Hand, urgent: true, name: 'An agent asks you', text: 'It would like to do something that it may not do' },
	[Kind.ANSWERS]: { icon: MessageCircle, name: 'Answers to your reports', text: 'What the operator writes back' },
	[Kind.STANDS]: { icon: ArchiveX, urgent: true, name: 'Something stands still', text: 'Backup, journal, disk, the second instance or the witness' },
	[Kind.WRITES]: { icon: Server, name: 'Another instance writes', text: 'Somebody handed over the work. If an instance takes over by itself, a mail always comes' }
};
/** A kind that a newer backend knows is one like any other. */
export const lookOf = (kind: Kind): Look => looks[kind] ?? looks[Kind.UNSPECIFIED];

export const mailWays: Record<MailWay, string> = {
	[MailWay.UNSPECIFIED]: '',
	[MailWay.AT_ONCE]: 'At once',
	[MailWay.DAILY]: 'Once a day',
	[MailWay.NEVER]: 'Never'
};

export const presetNames: Record<WaysPreset, string> = {
	[WaysPreset.UNSPECIFIED]: '',
	[WaysPreset.QUIET]: 'Only what is urgent',
	[WaysPreset.ALL]: 'Everything by mail',
	[WaysPreset.OWN]: 'My own choice'
};

/** What there is to choose from, in idp or in a program; `push`: it has devices as well. */
export const presets = (place: string, push = false) =>
	[
		[WaysPreset.QUIET, `The rest waits in ${place}, or comes in one mail a day`],
		[WaysPreset.ALL, `At once, whenever something happens${push ? ', and on your devices' : ''}`],
		[WaysPreset.OWN, 'As it is set below']
	].map(([id, text]) => ({ id: id as WaysPreset, name: presetNames[id as WaysPreset], text: text as string }));

/** What nobody can switch off, in words. */
export const always = {
	everybody: [
		'Codes and links that you ask for',
		'Somebody signs in with a new browser, or types your password in a new place',
		'Your password, passkeys, app, recovery codes or addresses change',
		'Your account moves, is reset or is removed',
		'You become an administrator, or are none any more'
	],
	admins: ['Somebody uses a command at the machine itself', 'Many wrong passwords come through a program']
};
