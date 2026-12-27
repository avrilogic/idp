/**
 * What the page says when a program sent somebody here with something that idp
 * cannot answer. The address holds only the word: whoever writes an address
 * must not be able to write the text.
 */
const problems = {
	'unknown-program': {
		title: 'Unknown program',
		text: 'The program that sent you here is not known. Whoever runs it has to register it first.'
	},
	'redirect-address': {
		title: 'Wrong address',
		text: 'The program wants its answer at an address that is not registered for it. Whoever runs it has to correct that.'
	},
	'request-over': {
		title: 'This sign-in is over',
		text: 'It took too long, was used already, or began in another browser. Go back to the program and sign in there again.'
	},
	unreadable: {
		title: 'Something is missing',
		text: 'The program sent a request that cannot be read. Go back to it and try again.'
	}
};

export function problem(reason: string | null) {
	return Object.hasOwn(problems, reason ?? '') ? problems[reason as keyof typeof problems] : problems.unreadable;
}
