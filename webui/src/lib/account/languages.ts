// The languages to choose from, each by its own name. Another tag is possible
// (backend/crates/core/src/account/model.rs), but nobody has to type one.
const tags = [
	...['en', 'de', 'fr', 'es', 'it', 'pt', 'pt-BR', 'nl', 'da', 'sv', 'nb', 'fi', 'pl', 'cs', 'sk', 'hu', 'ro', 'bg', 'el', 'tr'],
	...['uk', 'ru', 'hr', 'sr', 'sl', 'et', 'lv', 'lt', 'ar', 'he', 'fa', 'hi', 'id', 'vi', 'th', 'ja', 'ko', 'zh-Hans', 'zh-Hant']
];

/** What a language calls itself. */
export function languageName(tag: string): string {
	const name = new Intl.DisplayNames([tag], { type: 'language', fallback: 'code' }).of(tag) ?? tag;
	return name[0]!.toLocaleUpperCase(tag) + name.slice(1);
}

/** For the choice, with the one that somebody has already. */
export const languages = (now: string): [string, string][] => {
	const all = now && !tags.includes(now) ? [...tags, now] : tags;
	const named = all.map((tag): [string, string] => [tag, languageName(tag)]);
	return [['none', 'Not said'], ...named.sort((a, b) => a[1].localeCompare(b[1], 'en'))];
};
