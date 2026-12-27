import { HealthState, type HealthItem } from '../gen/idp/v1/health_pb.js';
import { when } from '../format.js';

const some = (n: bigint, one: string, many: string) => (n === 1n ? `1 ${one}` : `${n} ${many}`);

interface Words {
	title: string;
	text: (i: HealthItem) => string;
	/** What to do when it is late, or not set up. */
	late?: string;
	off?: string;
}

const words: Record<string, Words> = {
	backup: {
		title: 'Backup',
		text: (i) => (i.at ? `Last one ${when(i.at)}, ${some(i.count, 'is', 'are')} kept` : 'None yet'),
		late: 'The last night was left out. The log of the service says why.',
		off: 'If the machine breaks, everything is lost. Set IDP_BACKUP_DIR and IDP_BACKUP_KEY.'
	},
	journal: {
		title: 'Journal',
		text: (i) => (i.count ? `${some(i.count, 'entry', 'entries')} of the log not in it yet, since ${when(i.at)}` : 'Has every entry of the log'),
		late: 'After a restore, idp would not know what was ended since. The log of the service says why.',
		off: 'It comes with the backup.'
	},
	disk: {
		title: 'Disk',
		text: (i) => `${i.count} % full`,
		late: 'Once it is full, nobody can sign in any more. Make room on the machine of idp.',
		off: 'It is looked at together with the backup.'
	},
	mail: {
		title: 'Mail',
		text: (i) => (i.count ? `${some(i.count, 'letter waits', 'letters wait')}` : 'Nothing waits'),
		late: 'The mail server does not take them. Send a test mail under Settings.',
		off: 'No mail server is set: nobody can join or find the way back.'
	},
	logouts: {
		title: 'Sign-outs',
		text: (i) => (i.count ? `${some(i.count, 'program has', 'programs have')} not heard of one yet` : 'Every program has heard of them'),
		late: 'A program does not answer. idp goes on trying for a day.'
	},
	events: {
		title: 'Programs that ask',
		text: (i) => (i.count ? `${some(i.count, 'program', 'programs')} not heard of, the longest since ${when(i.at)}` : 'All of them are there'),
		late: 'Nobody can sign in there now, and what is open there closes within a day. Look whether the program runs; if it is gone for good, remove it under Programs.'
	},
	keys: {
		title: 'Signing keys',
		text: (i) => (i.at ? `Next change ${when(i.at)}` : 'Made when a program first asks'),
		late: 'They should have changed by now. The log of the service says why.'
	},
	passwords: {
		title: 'Password checks',
		text: (i) => (i.count ? `${some(i.count, 'waits', 'wait')} for a turn` : 'Nobody waits')
	},
	copy: {
		title: 'Second instance',
		text: (i) => (i.at ? `None since ${when(i.at)}; idp goes on alone` : 'Has every change'),
		late: 'If this machine breaks now, what was changed since is lost. On the other machine: `idp instance status` says why it does not follow, and follow.sh makes it a copy again.'
	},
	witness: {
		title: 'Witness',
		text: (i) => (i.at ? `Last heard of ${when(i.at)}` : 'Answers'),
		late: 'Without it no instance takes over by itself. Look whether it runs, and whether both machines reach it.',
		off: 'If the machine of idp breaks, somebody has to say that the other one takes over.'
	},
	stranger: {
		title: 'Port between the instances',
		text: (i) => (i.at ? `Somebody with an unknown key came ${when(i.at)}, and was refused` : 'Nobody else came'),
		late: 'If one of the instances has a new key, its certificate is missing at the other one. Else find out who it was.'
	},
	refused: {
		title: 'Failed sign-ins',
		text: (i) => `${i.count >= 1000n ? 'Over 1000' : i.count} in the last hour`
	}
};

/** What to say about something that is watched. */
export function describe(i: HealthItem): { title: string; text: string; advice?: string } {
	const w = words[i.name];
	if (!w) return { title: i.name, text: String(i.count) };
	const off = i.state === HealthState.OFF;
	return {
		title: w.title,
		text: off ? 'Not set up' : w.text(i),
		advice: off ? w.off : i.state === HealthState.LATE ? w.late : undefined
	};
}
