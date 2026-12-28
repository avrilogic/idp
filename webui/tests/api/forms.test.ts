// The schemas of the forms against the backend: neither may refuse what the
// other takes, or somebody gets stuck or sees an error too late.
import { Code, ConnectError } from '@connectrpc/connect';
import { safeParse } from 'valibot';
import { expect, it } from 'vitest';
import { toLimits, untilOf } from '../../src/lib/account/keys.js';
import { key, newPassword } from '../../src/lib/account/schema.js';
import { emptyRule, toRule } from '../../src/lib/admin/rule.js';
import { groupName, lines, network, newProgram, type ProgramSettings, rule, type RuleForm, username } from '../../src/lib/admin/schema.js';
import { Proof } from '../../src/lib/gen/idp/v1/program_pb.js';
import { fieldNotes } from './agent.js';
import { newPerson } from './client.js';
import { AWAY } from './program.js';
import { newAdmin } from './protected.js';

/** Whether the backend takes it. */
function taken(call: Promise<unknown>): Promise<boolean> {
	return call.then(
		() => true,
		(err) => {
			// Any other refusal would compare something else.
			expect(Code[ConnectError.from(err).code]).toBe(Code[Code.InvalidArgument]);
			return false;
		}
	);
}

it.each([
	[14, false],
	[15, true],
	[200, true],
	[201, false]
])('form and backend agree about a new password of %i characters', async (length, fine) => {
	const { browser } = await newPerson();
	const values = { password: 'kq3v9x0hz2m4c8r1t'.repeat(20).slice(0, length) };
	const backend = await taken(browser.factor.setPassword(values));
	expect({ form: safeParse(newPassword, values).success, backend }).toEqual({ form: fine, backend: fine });
});

it('form and backend agree about what administrators enter', async () => {
	const { browser: b, act, email } = await newAdmin();
	const some = crypto.randomUUID();
	const { id } = (await b.people.listPeople({ search: email })).people[0]!;

	for (const name of ['a', 'ab', '1ab', 'a b', 'äb', '', `a${some.slice(0, 31).replaceAll('-', '')}`, 'a'.repeat(33)]) {
		const { version } = await b.people.getPerson({ id });
		// Two letters somebody else may have already.
		const own = name === 'ab' ? `x${some.slice(0, 4)}` : name;
		const backend = await taken(b.people.setUsername({ id, version, username: own }));
		expect({ name, form: safeParse(username, { username: own }).success }).toEqual({ name, form: backend });
	}
	for (const length of [0, 80, 81]) {
		const name = some.repeat(3).slice(0, length);
		const backend = await taken(b.people.addGroup({ name }));
		expect({ length, form: safeParse(groupName, { name }).success }).toEqual({ length, form: backend });
	}
	const right = { name: 'Wiki', icon: '', redirects: AWAY, afterLogout: '', backchannelLogout: '', rs256: false, pkceOptional: false, mayType: false, mayMove: false } satisfies ProgramSettings;
	const programs = [
		{ id: 'a'.repeat(65) },
		{ id: 'Wiki' },
		{ name: '' },
		{ redirects: '' },
		{ redirects: 'http://wiki.example.test/' },
		{ redirects: 'https://wiki.example.test/#x' },
		{ redirects: ` ${AWAY} \n\nhttp://localhost:1/x` },
		{ redirects: `${AWAY}\n`.repeat(21) },
		{ afterLogout: 'wiki' }
	];
	for (const [i, odd] of programs.entries()) {
		const v = { ...right, id: `w${i}-${some}`, ...odd };
		const settings = { ...v, redirects: lines(v.redirects), afterLogout: lines(v.afterLogout) };
		const backend = await taken(act((how) => b.program.addProgram({ id: v.id, settings, proof: Proof.SECRET }, how)));
		expect({ odd, form: safeParse(newProgram, { ...v, proof: 'secret', key: '' }).success }).toEqual({ odd, form: backend });
	}
});

it('form and backend agree about rules and networks', async () => {
	const { rights } = (await newAdmin()).browser;
	// Weighing refuses what saving does, and leaves nothing for the other tests.
	const some = crypto.randomUUID();
	const rules: Partial<RuleForm>[] = [{ name: '' }, { name: some.repeat(3).slice(0, 80) }, { name: some.repeat(3).slice(0, 81) }, { who: 'these' }, { who: 'keys' }, { where: 'some' }, { what: 'actions' }];
	for (const odd of rules) {
		const f: RuleForm = { ...emptyRule, name: some, ...odd };
		const backend = await taken(rights.weigh({ change: { case: 'setRule', value: { rule: toRule('', f) } } }));
		expect({ odd, form: safeParse(rule, f).success }).toEqual({ odd, form: backend });
	}
	const ranges = (n: number) => Array.from({ length: n }, (_, i) => `10.0.${i}.0/24`).join('\n');
	for (const odd of [{}, { name: '' }, { name: some.repeat(3).slice(0, 81) }, { ranges: ' \n' }, { ranges: ranges(20) }, { ranges: ranges(21) }]) {
		const f = { name: some, ranges: '2001:db8::/32\n 203.0.113.7', ...odd };
		const backend = await taken(rights.weigh({ change: { case: 'setNetwork', value: { network: { name: f.name, ranges: lines(f.ranges) } } } }));
		expect({ odd, form: safeParse(network, f).success }).toEqual({ odd, form: backend });
	}
});

it('form and backend agree about keys', async () => {
	const [{ browser, email }, { id, lets }] = await Promise.all([newPerson(), fieldNotes()]);
	await lets(email);
	const day = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 10);
	const right = { name: 'claude', agent: true, app: false, until: '90', day: '', may: [`${id} @read`] };
	const odds = [
		{ name: '' },
		{ name: 'x'.repeat(50) },
		{ name: 'x'.repeat(51) },
		{ name: 'a year', until: '365' },
		{ name: 'more than a year', until: 'date', day: day(370) },
		{ name: 'no end', until: 'never' },
		{ name: 'a script', until: 'never', agent: false },
		{ name: 'over', until: 'date', day: day(-2) },
		{ name: 'nowhere', may: [] },
		{ name: 'nothing', may: [`${id} @some`] },
		{ name: 'one thing', may: [`${id} @some`, `${id} notebook.read`] }
	];
	for (const odd of odds) {
		const f = { ...right, ...odd };
		const backend = await taken(browser.agent.makeKey({ name: f.name, agent: f.agent, until: untilOf(f), limits: toLimits(f.may) }));
		expect({ odd, form: safeParse(key, f).success }).toEqual({ odd, form: backend });
	}
});
