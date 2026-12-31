import type { Entry } from '../gen/idp/v1/log_pb.js';

/**
 * What the actions of the log mean, in the words of whoever reads it. The
 * backend writes `kind.what_happened`; words.test.ts finds those that are
 * missing here.
 */
const words: Record<string, string> = {
	'account.bring_back': 'brought back the account of',
	'account.cleared': 'heard that nothing is left of a deleted account in',
	'account.create': 'made an account for',
	'account.give_admin': 'gave the right to administer to',
	'account.join': 'opened an account',
	'account.move_in': 'connected the account with one in',
	'account.leave': 'removed the account of',
	'account.plan_reset': 'planned to take away the ways to sign in of',
	'account.purge': 'deleted an account for good',
	'account.recover': 'set a new password with a link by mail',
	'account.remove_photo': 'removed the photo',
	'account.rename': 'changed the name',
	'account.set_language': 'chose another language',
	'account.reset': 'took away the ways to sign in of',
	'account.resume': 'let in again',
	'account.set_groups': 'changed the groups of',
	'account.separate': 'gave an account back to',
	'account.set_only_here': 'said whether the password may be typed in programs',
	'account.set_photo': 'chose a photo',
	'account.set_username': 'changed the username of',
	'account.start_over': 'set a new password and took away the other ways to sign in of',
	'account.stop_reset': 'stopped the reset for',
	'account.suspend': 'suspended',
	'account.take_admin': 'took the right to administer from',
	'account.tick_off': 'ticked off a deleted account in',
	'account.told_duties': 'heard from a program about the duties of',
	'act.confirm': 'confirmed an act',
	'address.add': 'added an address',
	'address.remove': 'removed an address',
	'address.set_mail': 'chose another address for mails',
	'address.set_primary': 'chose another primary address',
	'address.set_program': 'chose the address that a program knows',
	'address.use_everywhere': 'chose one address for everything',
	'agent.change': 'changed a key of',
	'agent.connect': 'connected an app',
	'agent.end': 'ended a key of',
	'agent.make': 'made a key',
	'agent.new_secret': 'gave a key a new secret',
	'agent.refuse_wish': 'said no to an agent that asked for more',
	'agent.reuse': 'showed an old secret of an app, so it was cut off from',
	'agent.wish': 'asked for more, through an agent',
	'app.add': 'added an authenticator app',
	'app.remove': 'removed the authenticator app',
	'asking.begin': 'asked to connect a program',
	'asking.refuse': 'said no to a program that asked',
	'client.add_secret': 'made a new secret for the program',
	'client.allow': 'let somebody into the program',
	'client.change': 'changed the program',
	'client.approve': 'said yes to the program',
	'client.approve_anew': 'said yes to a new key of',
	'client.connect': 'used a line to add the program',
	'client.create': 'added the program',
	'client.forbid': 'kept somebody out of the program',
	'client.knows_where': 'said whether networks count in',
	'client.not_told': 'could not tell the program for a day that somebody was signed out',
	'client.remove': 'removed the program',
	'client.renew': 'used a line to give a new key to',
	'client.set_access': 'changed who may use the program',
	'code.reuse': 'used a code twice: signed out of the program',
	'emergency.end_sessions': 'signed everybody out from the machine',
	'emergency.link': 'made a link on the machine to sign in as',
	'emergency.open': 'opened sign-in after the restore',
	'emergency.reseal': 'changed the sealing key',
	'emergency.restore': 'restored a backup',
	'group.add': 'added a group',
	'group.remove': 'removed a group',
	'group.rename': 'renamed a group',
	'instance.alone': 'let one instance go on without the other:',
	'instance.hand_over': 'handed over to another instance:',
	'instance.single': 'went back to one instance:',
	'instance.take_over': 'let another instance take over:',
	'instance.together': 'has two instances again; this one writes:',
	'invitation.send': 'invited somebody',
	'invitation.withdraw': 'withdrew an invitation',
	'key.make': 'made a signing key',
	'key.remove': 'removed a signing key',
	'key.retire': 'retired a signing key',
	'key.use': 'began to sign with a new key',
	'manifest.accept': 'took a new list of actions and roles from',
	'manifest.allow': 'allowed the new actions and roles of',
	'manifest.put_off': 'left the new actions and roles waiting of',
	'manifest.refuse': 'refused a list with mistakes from',
	'manifest.wait': 'waits for a yes to new actions and roles of',
	'network.remove': 'removed a network',
	'network.set': 'set a network',
	'notifications.choose': 'chose what to be told, and how',
	'notifications.choose_in_program': 'chose what a program tells, and how',
	'outpost.add': 'added an outpost',
	'outpost.change': 'changed how an outpost guards',
	'outpost.guard': 'let an outpost guard',
	'outpost.join': 'joined with its line: an outpost',
	'outpost.new_line': 'made a new line for an outpost',
	'outpost.remove': 'removed an outpost',
	'own_role.remove': 'removed a role of our own in',
	'own_role.set': 'set a role of our own in',
	'pairing.make': 'made a line that connects a program',
	'pairing.refused': 'was refused with a line that connects a program',
	'pairing.withdraw': 'withdrew a line that connects a program',
	'passkey.add': 'added a passkey',
	'passkey.remove': 'removed a passkey',
	'passkey.rename': 'renamed a passkey',
	'password.remove': 'removed the password',
	'password.set': 'set a new password',
	'password.unlock': 'switched the password on again of',
	'recovery.new': 'made new recovery codes',
	'role.give': 'gave a role in',
	'role.take': 'took away a role in',
	'rule.remove': 'removed a rule',
	'rule.set': 'set a rule',
	'service_session.start': 'signed in to',
	'session.end': 'signed out a browser',
	'session.end_others': 'signed out all other browsers',
	'session.refuse': 'did not get in: wrong password, code or passkey',
	'session.renew': 'signed in once more to confirm',
	'session.start': 'signed in',
	'tenant.create': 'set up this service',
	'tenant.rename': 'renamed this service',
	'tenant.set_asking': 'changed how programs connect',
	'tenant.set_gathering': 'changed how long mails about changes wait',
	'tenant.set_sign_up': 'changed who may open an account',
	'upstream.link': 'linked an account elsewhere',
	'upstream.remove': 'took away signing in with another service',
	'upstream.set': 'set up signing in with another service',
	'visit.end': 'signed out, on one browser, of',
	'upstream.unlink': 'removed the link to an account elsewhere'
};

export const what = (action: string): string => words[action] ?? action;

/** Who did it. `me` is the account of whoever reads. */
export function who({ by, byName }: Entry, me: string): string {
	switch (by.case) {
		case 'person':
			return by.value === me ? 'You' : byName || 'Somebody who is gone';
		case 'command':
			return 'The command line';
		case 'clockwork':
			return 'idp';
		default:
			return 'Somebody';
	}
}

/** What it was done to: a program, or an account unless they did it themselves. */
export function whom(e: Entry, me: string): string {
	if (e.programName) return e.programName;
	const [kind, id] = e.object.split(':', 2);
	if (kind === 'client') return id ?? '';
	if (kind === 'instance') return `number ${id}`;
	if (kind !== 'account' || (e.by.case === 'person' && e.by.value === id)) return '';
	return id === me ? 'your account' : e.objectName;
}

/** What was done, before `whom`: "ended a key of" only if somebody is named. */
export const did = (e: Entry, me: string): string => (whom(e, me) ? what(e.action) : what(e.action).replace(/ of$/, ''));

/** One line of a timeline. What the reader did themselves begins with the verb. */
export function sentence(e: Entry, me: string): string {
	const by = who(e, me);
	const text = [by === 'You' ? '' : by, did(e, me), whom(e, me)].filter(Boolean).join(' ');
	const said = text.replace(/ (an|the) account (for|of) your account$/, ' your account');
	return said[0]!.toUpperCase() + said.slice(1);
}
