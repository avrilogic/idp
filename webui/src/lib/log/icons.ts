import type { Component } from 'svelte';
import AppWindow from '@lucide/svelte/icons/app-window';
import AtSign from '@lucide/svelte/icons/at-sign';
import Bell from '@lucide/svelte/icons/bell';
import Bot from '@lucide/svelte/icons/bot';
import KeyRound from '@lucide/svelte/icons/key-round';
import LifeBuoy from '@lucide/svelte/icons/life-buoy';
import LogIn from '@lucide/svelte/icons/log-in';
import LogOut from '@lucide/svelte/icons/log-out';
import DoorClosedLocked from '@lucide/svelte/icons/door-closed-locked';
import Fence from '@lucide/svelte/icons/fence';
import Mail from '@lucide/svelte/icons/mail';
import ListChecks from '@lucide/svelte/icons/list-checks';
import Network from '@lucide/svelte/icons/network';
import Plug from '@lucide/svelte/icons/plug';
import ScrollText from '@lucide/svelte/icons/scroll-text';
import Server from '@lucide/svelte/icons/server';
import ShieldAlert from '@lucide/svelte/icons/shield-exclamation-point';
import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
import UserRound from '@lucide/svelte/icons/user-round';
import UsersRound from '@lucide/svelte/icons/users-round';

/** By the first word of an action. */
const kinds: Record<string, Component> = {
	account: UserRound,
	act: KeyRound,
	address: AtSign,
	agent: Bot,
	app: KeyRound,
	client: AppWindow,
	code: ShieldAlert,
	emergency: LifeBuoy,
	group: UsersRound,
	instance: Server,
	invitation: Mail,
	key: KeyRound,
	manifest: ListChecks,
	network: Network,
	notifications: Bell,
	outpost: DoorClosedLocked,
	own_role: ListChecks,
	pairing: Plug,
	passkey: KeyRound,
	password: KeyRound,
	recovery: LifeBuoy,
	role: ListChecks,
	rule: Fence,
	service_session: LogIn,
	session: LogIn,
	tenant: SlidersHorizontal,
	upstream: SlidersHorizontal,
	visit: LogOut
};
/** Actions that do not go with the others of their kind. */
const others: Record<string, Component> = {
	'agent.connect': Plug,
	'agent.reuse': ShieldAlert,
	'session.end': LogOut,
	'session.end_others': LogOut,
	'session.refuse': ShieldAlert,
	'client.not_told': ShieldAlert,
	'client.approve': Plug,
	'client.approve_anew': Plug,
	'client.connect': Plug,
	'client.renew': Plug,
	'pairing.refused': ShieldAlert
};
/** What somebody should notice when reading over it. */
export const alarming = new Set(['agent.reuse', 'instance.alone', 'session.refuse', 'code.reuse', 'client.not_told', 'manifest.refuse', 'pairing.refused']);

export const iconOf = (action: string): Component => others[action] ?? kinds[action.split('.')[0]!] ?? ScrollText;
