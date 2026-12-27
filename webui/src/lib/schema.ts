// The fields that the forms share, as Valibot schemas. Pure: no Svelte in here.
// They say early what the backend would refuse; the backend checks it all again
// (constitution, principle IV). tests/api/forms.test.ts holds the limits of the
// modules' schemas against the backend.
import * as v from 'valibot';

/** A line or a text without the spaces around it, 1 (or 0) to `most` characters. */
export const text = (name: string, most: number, least = 1) =>
	v.pipe(
		v.string(),
		v.trim(),
		v.minLength(least, `${name} is missing.`),
		v.maxLength(most, `${name} must have at most ${most} characters.`)
	);

// rfcEmail, not email: that one refuses me@localhost, which the backend takes.
export const email = v.pipe(
	v.string(),
	v.trim(),
	v.nonEmpty('The e-mail address is missing.'),
	v.maxLength(254, 'Enter a valid e-mail address.'),
	v.rfcEmail('Enter a valid e-mail address.')
);
