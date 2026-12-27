import { people } from '../api.js';

/** What accounts are called, by id. Whoever is gone for good is missing. */
export async function namesOf(ids: Iterable<string>, known: Iterable<{ id: string; name: string }> = []): Promise<Map<string, string>> {
	const names = new Map([...known].map((p) => [p.id, p.name]));
	const missing = [...new Set(ids)].filter((id) => id && !names.has(id));
	const found = await Promise.all(missing.map((id) => people.getPerson({ id }).catch(() => null)));
	for (const one of found) if (one?.person) names.set(one.person.id, one.person.name);
	return names;
}

/** What groups are called, by id. */
export const groupNames = (groups: { id: string; name: string }[]) => new Map(groups.map((g) => [g.id, g.name]));
