import type { Component, Snippet } from 'svelte';
import type { Part } from '../account/protection.js';
import type { Factors } from '../gen/idp/v1/factor_pb.js';
import type { Me, Session } from '../gen/idp/v1/me_pb.js';
import type { Visit } from '../gen/idp/v1/visit_pb.js';

/** A program as the pages show it. */
export interface Program {
	id: string;
	name: string;
	/** Out of icons.ts, or empty. */
	icon: string;
}

/** Which step a page outside is; the others have none. */
export type Moment = 'signin' | 'address' | 'code' | 'name';

/** What a page outside gives to the door of a look. */
export interface DoorProps {
	title: string;
	text?: string | Snippet;
	error?: string;
	moment?: Moment;
	/** The program that waits; null: none, undefined: its name is still to come. */
	goal?: Program | null;
	/** What is known of the person already. */
	person?: { email?: string; confirmed?: boolean; name?: string };
	/** What this idp is called. */
	tenant?: string;
	children: Snippet;
}

/** What the account page gives to the head of a look. */
export interface HeadProps {
	me: Me;
	/** An address that shows the photo; empty if there is none. */
	photo: string;
	/** Null until it is loaded, as the lists are empty until then. */
	factors: Factors | null;
	sessions: Session[];
	visits: Visit[];
	changePhoto: () => unknown;
}

/** What the first page of the administration gives to the board of a look. */
export interface BoardProps {
	/** What this idp is called, and where it is. */
	name: string;
	host: string;
	/** Whether all is well, in one line and one sentence. */
	good: boolean;
	title: string;
	text: string;
	figures: { n: string; what: string; href: string }[];
	/** One for each thing that is watched. */
	watched: Part['state'][];
}

/** The parts that only one look has. */
export interface Frame {
	Mark: Component<{ size?: number }>;
	Door: Component<DoorProps>;
	Head: Component<HeadProps>;
	Board: Component<BoardProps>;
	/** The small picture in the picker. */
	Mini: Component;
}

export interface Stop {
	title: string;
	note?: string;
}

/** Opening an account. */
const JOINING: Record<Exclude<Moment, 'signin'>, number> = { address: 0, code: 1, name: 2 };

/** The stops before the program, and at which one somebody is. */
export function wayOf(moment: Moment, browser: string): { stops: Stop[]; at: number } {
	if (moment === 'signin') return { stops: [{ title: 'You', note: browser }, { title: 'idp', note: 'you are here' }], at: 1 };
	return { stops: [{ title: 'Address' }, { title: 'Code' }, { title: 'Name' }], at: JOINING[moment] };
}

export const firstName = (name: string): string => name.trim().split(/\s+/)[0] ?? '';
