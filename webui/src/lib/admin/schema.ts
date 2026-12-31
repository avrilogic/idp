import * as v from 'valibot';
import { email, text } from '../schema.js';

export const username = v.object({
	username: v.pipe(
		v.string(),
		v.trim(),
		v.toLowerCase(),
		v.regex(/^([a-z][a-z0-9._-]{1,31})?$/, 'Use 2 to 32 of a-z, 0-9, - _ and ., beginning with a letter.')
	)
});
export const groupName = v.object({ name: text('The name', 80) });
export const invitation = v.object({ email });
export const testMail = v.object({ to: email });
/** An empty secret keeps the one there is. */
const visible = (what: string) => v.pipe(v.string(), v.trim(), v.regex(/^[!-~]*$/, `${what} has no spaces in it.`));
export const upstream = v.object({
	clientId: v.pipe(visible('The client ID'), v.nonEmpty('The client ID is missing.')),
	clientSecret: visible('The client secret')
});
export const tenant = v.object({ name: text('The name', 80), openSignUp: v.boolean(), programsMayAsk: v.boolean(), gatherMinutes: v.string() });

/** How long mails about changes may wait, and what is set, if it is none of these. */
export function gathering(now: string): [string, string][] {
	const all = [...new Set([0, 1, 2, 3, 5, 10, Number(now)])].sort((a, b) => a - b);
	return all.map((n) => [String(n), n ? `After ${n} ${n === 1 ? 'minute' : 'minutes'} without another change` : 'At once, one for each']);
}

/** The addresses in a field with one in each line. */
export const lines = (s: string) =>
	s
		.split('\n')
		.map((line) => line.trim())
		.filter(Boolean);

/** An address idp may send people to. The backend looks more closely. */
function isAddress(s: string): boolean {
	const url = URL.canParse(s) ? new URL(s) : undefined;
	const local = ['localhost', '127.0.0.1', '[::1]'].includes(url?.hostname ?? '');
	return !!url && (url.protocol === 'https:' || (local && url.protocol === 'http:')) && !/[*#\s]/.test(s) && !url.username;
}

const addresses = v.pipe(
	v.string(),
	v.check((s) => lines(s).length <= 20, 'At most 20 addresses.'),
	v.check((s) => lines(s).every(isAddress), 'Write whole addresses with https://, one in each line, without # and *.')
);

/** How long a role lasts, in days; `date`: until the end of a chosen one. */
export const spans = [
	['never', 'No end'],
	['1', 'For a day'],
	['7', 'For a week'],
	['30', 'For a month'],
	['date', 'Until a day…']
] as const;
/** When it ends; undefined: never, or the day is not chosen yet. */
export function endOf({ until, day }: { until: string; day: string }, now = new Date()): Date | undefined {
	if (until === 'never') return undefined;
	if (until !== 'date') return new Date(now.getTime() + Number(until) * 86_400_000);
	const end = new Date(`${day}T23:59:59`);
	return Number.isNaN(end.getTime()) ? undefined : end;
}
export const giving = v.pipe(
	v.object({
		to: v.pipe(v.string(), v.nonEmpty('Choose who gets it.')),
		role: v.pipe(v.string(), v.nonEmpty('Choose a role.')),
		until: v.picklist(spans.map(([value]) => value)),
		day: v.string(),
		why: text('The reason', 200, 0)
	}),
	v.forward(
		v.check((f) => f.until !== 'date' || (endOf(f) ?? 0) > new Date(), 'Choose a day that lies ahead.'),
		['day']
	)
);
export const ownRole = v.object({ name: text('The name', 80), actions: v.pipe(v.array(v.string()), v.nonEmpty('Choose at least one action.')) });

const ids = v.array(v.string());
/** Without its name: what decides whom it takes what from. */
const ruled = {
	who: v.picklist(['everybody', 'these', 'keys']),
	groups: ids,
	people: ids,
	what: v.picklist(['read', 'change', 'manage', 'actions']),
	where: v.picklist(['all', 'some']),
	programs: ids,
	/** For chosen actions: whose they are. */
	program: v.string(),
	actions: ids,
	networks: ids,
	with: v.picklist(['any', 'second_factor', 'passkey']),
	lately: v.boolean()
};
export const rule = v.pipe(
	v.object({ name: text('The name', 80), ...ruled }),
	v.forward(
		v.partialCheck([['who'], ['groups'], ['people']], (f) => f.who !== 'these' || f.groups.length + f.people.length > 0, 'Choose at least one group or person.'),
		['groups']
	),
	v.forward(
		v.partialCheck([['what'], ['where'], ['programs']], (f) => f.what === 'actions' || f.where === 'all' || f.programs.length > 0, 'Choose at least one program.'),
		['programs']
	),
	v.forward(v.partialCheck([['what'], ['program']], (f) => f.what !== 'actions' || !!f.program, 'Choose the program.'), ['program']),
	v.forward(v.partialCheck([['what'], ['program'], ['actions']], (f) => f.what !== 'actions' || !f.program || f.actions.length > 0, 'Choose at least one action.'), ['actions'])
);
export type RuleForm = v.InferOutput<typeof rule>;
/** The backend says which range is none. */
export const network = v.object({
	name: text('The name', 80),
	ranges: v.pipe(
		v.string(),
		v.check((s) => lines(s).length > 0, 'Write at least one address or range.'),
		v.check((s) => lines(s).length <= 20, 'At most 20 ranges.')
	)
});

const settings = {
	name: text('The name', 80),
	/** Out of look/icons.ts, or empty. */
	icon: v.string(),
	redirects: v.pipe(
		addresses,
		v.check((s) => lines(s).length > 0, 'The program needs at least one address.')
	),
	afterLogout: addresses,
	backchannelLogout: v.pipe(
		v.string(),
		v.trim(),
		v.check((s) => !s || isAddress(s), 'Write the whole address with https://, without # and *.')
	),
	rs256: v.boolean(),
	pkceOptional: v.boolean(),
	mayType: v.boolean(),
	mayMove: v.boolean()
};
export const programSettings = v.object(settings);
export const newProgram = v.object({
	...settings,
	id: v.pipe(
		v.string(),
		v.trim(),
		v.nonEmpty('The client id is missing.'),
		v.regex(/^[a-z0-9._-]{1,64}$/, 'Use up to 64 of a-z, 0-9, - _ and .')
	),
	proof: v.picklist(['secret', 'key', 'nothing']),
	key: v.string()
});
/** How long a line for a program works, in minutes. */
export const lengths = [
	['15', 'For 15 minutes'],
	['60', 'For an hour'],
	['1440', 'For a day'],
	['10080', 'For a week']
] as const;
/** The code of a program that asks, written as the program shows it. */
export const codeText = (typed: string) =>
	typed
		.replace(/[\s-]/g, '')
		.toUpperCase()
		.replace(/^(.{4})(?=.)/, '$1-');
export const askingCode = v.object({
	code: v.pipe(v.string(), v.transform(codeText), v.regex(/^[A-Z]{4}-[A-Z]{4}$/, 'It has eight letters, like WDJB-MJHT.'))
});
export const askingName = v.object({ name: text('The name', 80, 0) });
export const newLine = v.object({
	name: text('The name', 80, 0),
	host: v.pipe(
		v.string(),
		v.trim(),
		v.check((s) => !s || isAddress(s.includes('://') ? s : `https://${s}`), 'Write the address of the program, like https://notes.example.org.')
	),
	minutes: v.picklist(lengths.map(([value]) => value))
});
export const outpostName = v.object({ name: text('The name', 80) });
/** What stands for everything below ends with /*; the backend looks more closely. */
const isPath = (s: string) => /^\/[^\s*?#;\\]*$|^\/[^\s*?#;\\]+\/\*$/.test(s);
const header = v.pipe(v.string(), v.trim(), v.regex(/^[A-Za-z0-9-]*$/, 'A header name has letters, digits and -.'));
const guarding = {
	free: v.pipe(
		v.string(),
		v.check((s) => lines(s).length <= 50, 'At most 50 paths.'),
		v.check((s) => lines(s).every(isPath), 'Write one path in each line, like /health, or /api/* for everything below.')
	),
	user: header,
	person: header,
	mail: header,
	groups: header,
	sensitive: v.boolean()
};
export const newHost = v.object({
	name: text('The name', 80),
	host: v.pipe(
		v.string(),
		v.trim(),
		v.nonEmpty('The address is missing.'),
		v.check((s) => isAddress(s.includes('://') ? s : `https://${s}`), 'Write the address of the app, like https://wiki.example.org.')
	),
	...guarding
});
export type HostForm = v.InferOutput<typeof newHost>;
export type NewProgram = v.InferOutput<typeof newProgram>;
export type ProgramSettings = v.InferOutput<typeof programSettings>;
