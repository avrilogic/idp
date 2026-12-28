import { create } from '@bufbuild/protobuf';
import { timestampFromDate } from '@bufbuild/protobuf/wkt';
import { expect, it } from 'vitest';
import { FactSchema, Fact_Step, HadSchema, Needed, WhyNotResponseSchema, type Holder } from '../gen/idp/v1/rights_pb.js';
import { fact, had, wouldWork } from './why.js';

const now = new Date(2026, 11, 25, 12, 0);
const earlier = new Date(2026, 11, 25, 11, 58);
const lately = timestampFromDate(earlier);
// As the machine writes it: 11:58 or 11:58 AM.
const at = `Today, ${new Intl.DateTimeFormat(undefined, { timeStyle: 'short' }).format(earlier)}`;
const about = { person: 'Bob', program: 'Field Notes', groups: new Map([['f', 'Family']]), people: new Map([['ada', 'Ada']]), rules: new Map([['r', 'Managing from home']]), networks: new Map([['h', 'Home']]), now };
const group = { who: { case: 'groupId', value: 'f' } } as Holder;
const self = { who: { case: 'accountId', value: 'bob' } } as Holder;
const said = (f: Parameters<typeof create<typeof FactSchema>>[1]) => Object.values(fact(create(FactSchema, f), about)).filter(Boolean).join(' | ');

it('says every step, and what it rests on', () => {
	expect(said({ step: Fact_Step.FRESH, ok: true, heard: lately })).toBe(`Field Notes has heard from idp lately | ${at}`);
	expect(said({ step: Fact_Step.FRESH, heard: lately })).toContain(`Last: ${at}.`);
	expect(said({ step: Fact_Step.FRESH })).toContain('It has never asked');
	expect(said({ step: Fact_Step.KNOWN })).toBe('Field Notes does not know this action');
	// Once through a group, however often it lets them in.
	expect(said({ step: Fact_Step.LET_IN, ok: true, letIn: [group, group, self] })).toBe('Bob may use Field Notes | through Family and by name');
	expect(said({ step: Fact_Step.LET_IN })).toContain('Bob may not use Field Notes');
	expect(said({ step: Fact_Step.IN_PERSON })).toContain('Keys and agents');
	expect(said({ step: Fact_Step.HAS })).toBe('No role of Bob contains it');
	expect(said({ step: Fact_Step.HAS, ok: true, through: { title: 'Editor', holder: group, why: 'writes' } })).toBe('A role contains it: Editor | through Family, “writes”');
	// What a newer idp may say.
	expect(said({ step: 99 as Fact_Step })).toBe('Something this page does not know');
});

it('speaks of a program that asks for itself', () => {
	const digest = { ...about, person: 'Digest', itself: true };
	const note = (step: Fact_Step) => fact(create(FactSchema, { step }), digest).note;
	expect(note(Fact_Step.LET_IN)).toBe('Only a role that is given to it by name lets it in.');
	expect(note(Fact_Step.IN_PERSON)).toBe('A program can never do this.');
	expect(note(Fact_Step.PROOF)).toContain('signs in nowhere');
	expect(wouldWork(create(WhyNotResponseSchema, { facts: [{ step: Fact_Step.PROOF, proof: Needed.AGAIN }] }), about.networks)).toBe('');
});

it('says who ended what they had', () => {
	const role = { title: 'Editor', holder: self };
	const told = (takenBy: string) => had(create(HadSchema, { role, endedAt: lately, takenBy }), about);
	expect(told('ada')).toBe(`Editor, given to them: taken away by Ada, ${at}`);
	expect(told('gone')).toContain('taken away by somebody');
	expect(told('')).toContain('ended by itself');
});

const home = { is: { case: 'networkId', value: 'h' } } as const;
const passkey = { is: { case: 'with', value: Needed.PASSKEY }, met: true } as const;

it('says which rule it was, and what the program asks for', () => {
	const rule = { step: Fact_Step.RULE, ruleId: 'r' };
	expect(said({ ...rule, ok: true, conditions: [home, passkey] })).toBe('The rule “Managing from home” | ✗ from Home, ✓ signed in with a passkey');
	expect(said(rule)).toBe('The rule “Managing from home” | It knows no way around.');
	expect(said({ step: Fact_Step.PROOF, proof: Needed.SECOND_FACTOR })).toContain('signed in with a second factor, within the last 15 minutes');
});

it('says what would work', () => {
	const works = (facts: Parameters<typeof said>[0][], needs = Needed.UNSPECIFIED) => wouldWork(create(WhyNotResponseSchema, { facts: facts as never, needs }), about.networks);
	const rule = { step: Fact_Step.RULE, conditions: [home] };
	expect(works([rule], Needed.PASSKEY)).toBe('It would work from Home, or signed in with a passkey.');
	expect(works([rule])).toBe('It would work from Home.');
	expect(works([{ ...rule, ok: true }], Needed.AGAIN)).toBe('It would work signed in within the last 15 minutes.');
	const answer = create(WhyNotResponseSchema, { facts: [rule], needs: Needed.PASSKEY });
	expect(wouldWork(answer, about.networks, true)).toBe('It would work signed in with a passkey.');
	expect(fact(create(FactSchema, rule), { ...about, blind: true }).note).toBe(`✗ from Home. No network counts in ${about.program}.`);
	expect(works([rule, { step: Fact_Step.PROOF, proof: Needed.AGAIN }], Needed.PASSKEY)).toBe('It would work signed in with a passkey, within the last 15 minutes.');
	// Each of two rules may want another place.
	expect(works([rule, rule])).toBe('');
	expect(works([{ step: Fact_Step.HAS }])).toBe('');
});
