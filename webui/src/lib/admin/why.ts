import { timestampDate } from '@bufbuild/protobuf/wkt';
import { dayAndTime } from '../format.js';
import { Fact_Step, Needed, type Condition, type Fact, type Had, type WhyNotResponse } from '../gen/idp/v1/rights_pb.js';
import { byWhat, joined, letIn, untilText } from './effect.js';
import { condition, signedIn } from './rule.js';

/** Of whom and of what the facts are. */
export interface About {
	person: string;
	program: string;
	/** It is no person who asks but a program, for itself. */
	itself?: boolean;
	/** What groups and people are called, by id. */
	groups: Map<string, string>;
	people: Map<string, string>;
	/** What rules and networks are called, by id. */
	rules?: Map<string, string>;
	networks?: Map<string, string>;
	/** No network counts in the program: nobody said that it knows where people are. */
	blind?: boolean;
	now?: Date;
}

/** One step of the answer, and what it rests on. */
export function fact(f: Fact, { person, program, itself, groups, rules, networks, blind, now }: About): { text: string; note: string } {
	switch (f.step) {
		case Fact_Step.FRESH: {
			const last = f.heard ? dayAndTime(timestampDate(f.heard), now) : '';
			if (f.ok) return { text: `${program} has heard from idp lately`, note: last };
			return { text: `${program} has not heard from idp lately`, note: last ? `Last: ${last}. Without it, it refuses what matters.` : 'It has never asked for its roles.' };
		}
		case Fact_Step.KNOWN:
			return { text: f.ok ? `${program} knows this action` : `${program} does not know this action`, note: '' };
		case Fact_Step.LET_IN:
			return f.ok
				? { text: `${person} may use ${program}`, note: letIn(f.letIn, groups) }
				: { text: `${person} may not use ${program}`, note: itself ? 'Only a role that is given to it by name lets it in.' : 'Any role there lets them in, too.' };
		case Fact_Step.IN_PERSON:
			return { text: f.ok ? 'It is them, in person' : 'It takes a person', note: f.ok ? '' : itself ? 'A program can never do this.' : 'Keys and agents can never do this.' };
		case Fact_Step.HAS: {
			const t = f.through;
			if (!t) return { text: `No role of ${person} contains it`, note: '' };
			return { text: `A role contains it: ${t.title}`, note: [byWhat(t.holder, groups), untilText(t.until), t.why && `“${t.why}”`].filter(Boolean).join(', ') };
		}
		case Fact_Step.RULE: {
			const all = f.conditions.map((c) => `${c.met ? '✓' : '✗'} ${condition(c, networks ?? new Map())}`);
			const dark = blind && f.conditions.some(isPlace) ? `. No network counts in ${program}.` : '';
			return { text: `The rule “${rules?.get(f.ruleId) ?? 'that is gone'}”`, note: all.join(', ') + dark || 'It knows no way around.' };
		}
		case Fact_Step.PROOF: {
			if (itself) return { text: 'The program wants to be sure who signed in', note: 'A program signs in nowhere, so it can never do this.' };
			return { text: f.ok ? 'They have just shown that it is them' : 'The program wants to be sure that it is them', note: `It asks for this: ${proven(f.proof)}.` };
		}
		default:
			return { text: 'Something this page does not know', note: '' };
	}
}

/** What a program asks for itself always has to be done lately. */
const proven = (needed: Needed) => (needed === Needed.AGAIN ? signedIn(needed) : `${signedIn(needed)}, within the last 15 minutes`);

const isPlace = (c: Condition) => c.is.case === 'networkId';

/** What would make a yes of a no, if the rest is right. */
export function wouldWork({ yes, needs, facts }: WhyNotResponse, networks: Map<string, string>, blind = false): string {
	if (yes) return '';
	const [one, more] = facts.filter((f) => (f.step === Fact_Step.RULE || f.step === Fact_Step.PROOF) && !f.ok);
	// Each wants something of its own, so with several a place alone is not enough.
	const places = one && !more && !blind ? one.conditions.filter(isPlace).map((c) => condition(c, networks)) : [];
	const lately = facts.some((f) => f.step === Fact_Step.PROOF && !f.ok);
	// Neither a key nor a program can sign in again.
	if (lately && needs === Needed.UNSPECIFIED) return '';
	const all = [...places, lately ? proven(needs) : signedIn(needs)].filter(Boolean);
	return all.length ? `It would work ${joined(all).replace(/ and ([^,]*)$/, ', or $1')}.` : '';
}

/** What they had until lately. */
export function had({ role, endedAt, takenBy }: Had, { people, groups, now }: About): string {
	const at = endedAt ? dayAndTime(timestampDate(endedAt), now) : '';
	const end = takenBy ? `taken away by ${people.get(takenBy) ?? 'somebody'}` : 'ended by itself';
	return `${role!.title}, ${byWhat(role!.holder, groups)}: ${end}, ${at}`;
}
