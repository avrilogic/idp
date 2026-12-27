/**
 * The looks, in the order the picker shows them. A look is an entry here, a
 * style sheet in src/looks and the four parts in frames.ts. `theme` are the
 * colours it comes in; each works in all of them.
 */
export const looks = [
	{ id: 'pass', name: 'Pass', theme: 'petrol' },
	{ id: 'ring', name: 'Ring', theme: 'violet' },
	{ id: 'words', name: 'Plain words', theme: 'tabletop' },
	{ id: 'lines', name: 'Lines', theme: 'blue' }
] as const;
export type LookId = (typeof looks)[number]['id'];

/** What a new visitor sees. src/app.html names it and the others, too, for the first paint. */
export const defaultLook = 'pass';
/** Where this browser keeps it. */
export const KEPT = 'idp-look';

export const known = (id: string | null | undefined): LookId => looks.find((l) => l.id === id)?.id ?? defaultLook;

/** The colours after another look was chosen: its own, unless the person took others than those of the old one. */
export function themeAfter(from: LookId, to: LookId, theme: string): string {
	const own = (id: LookId) => looks.find((l) => l.id === id)!.theme;
	return theme === own(from) ? own(to) : theme;
}
