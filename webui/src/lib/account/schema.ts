import * as v from 'valibot';
import { endOf } from '../admin/schema.js';
import { email, text } from '../schema.js';
import { actionsOf, levelOf, programsOf } from './keys.js';

const password = v.pipe(v.string(), v.nonEmpty('The password is missing.'));

export const signIn = v.object({ email, password });
/** Of the app or for the drawer; the backend tells them apart. */
export const code = v.object({ code: text('The code', 40) });
/** Whether a password is easy to guess is for the backend to say. */
export const SHORTEST = 15;
const chosen = v.pipe(
	v.string(),
	v.minLength(SHORTEST, `The password must have at least ${SHORTEST} characters.`),
	v.maxLength(200, 'The password must have at most 200 characters.')
);
export const newPassword = v.object({ password: chosen });

export const address = v.object({ email });
/** What a mail brought. */
const digits = v.pipe(
	v.string(),
	v.transform((s) => s.replace(/\s/g, '')),
	v.regex(/^\d{8}$/, 'The code has eight digits.')
);
export const mailCode = v.object({ code: digits });
export const newAccount = v.object({ name: text('The name', 80), password: chosen });
/** Of somebody whose account a program had: its password (`same`), which may be shorter, or a new one. */
export const movedAccount = v.pipe(
	v.object({ name: text('The name', 80), password: v.pipe(password, v.maxLength(200, 'The password must have at most 200 characters.')), same: v.boolean() }),
	v.forward(
		v.check((f) => f.same || f.password.length >= SHORTEST, `The password must have at least ${SHORTEST} characters.`),
		['password']
	)
);
/** With another service in place of a password. */
export const linkedAccount = v.object({ code: v.string(), name: text('The name', 80) });
export const linkedAccountWithCode = v.object({ code: digits, name: text('The name', 80) });
/** The code is asked for only if the account needs one. */
export const wayBack = v.object({ code: text('The code', 40, 0), password: chosen });
/** Of a passkey or of the person. */
export const oneName = v.object({ name: text('The name', 80) });

const YEAR = 366 * 86_400_000;
/** A key for a script or an agent, or the one of an app that connects itself. */
export const key = v.pipe(
	v.object({
		name: text('The name', 50),
		agent: v.boolean(),
		/** It connects itself, and always gets an end. */
		app: v.boolean(),
		/** Out of `spansFor`. */
		until: v.string(),
		day: v.string(),
		/** Written by keys.ts. */
		may: v.array(v.string())
	}),
	v.forward(
		v.check((f) => f.until !== 'date' || (endOf(f) ?? 0) > new Date(), 'Choose a day that lies ahead.'),
		['day']
	),
	v.forward(
		v.check((f) => !f.app || f.until !== 'date' || Number(endOf(f)) <= Date.now() + YEAR, 'An app ends after a year at most.'),
		['day']
	),
	v.forward(
		v.check((f) => f.may.length > 0, 'Choose at least one program.'),
		['may']
	),
	v.forward(
		v.check((f) => programsOf(f.may).every((p) => levelOf(f.may, p) !== 'some' || actionsOf(f.may, p).length > 0), 'Choose at least one thing in each program.'),
		['may']
	)
);
