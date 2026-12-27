/**
 * Attributes that keep password managers out of a field: twice one of them
 * overwrote settings with a login. Every field gets them unless it is a login field, which
 * says so with autocomplete="username" or "current-password". The pages where
 * people sign in to idp and choose how, also name "one-time-code" and
 * "new-password": there a password manager is wanted (constitution, IV).
 */
export type NoFillAttrs = Record<string, string | boolean | undefined>;

const LOGIN = new Set(['username', 'current-password', 'one-time-code', 'new-password']);

export function noFill(opts: { type?: string | null; autocomplete?: string | null } = {}): NoFillAttrs {
	if (opts.autocomplete && LOGIN.has(opts.autocomplete)) {
		return { autocomplete: opts.autocomplete };
	}
	return {
		autocomplete: opts.type === 'password' ? 'new-password' : 'off',
		'data-1p-ignore': true,
		'data-lpignore': 'true',
		'data-bwignore': true,
		'data-form-type': 'other'
	};
}
