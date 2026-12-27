import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { themes } from '../themes.js';
import { defaultLook, KEPT, known, looks, themeAfter } from './looks.js';

it('has every look where the first paint, the styles and the themes need it', () => {
	const html = readFileSync('src/app.html', 'utf8');
	expect(html).toContain(`data-look="${defaultLook}"`);
	expect(html).toContain(`'${KEPT}'`);
	expect(html).toContain(`[${looks.map((l) => `'${l.id}'`).join(', ')}]`);
	const css = readFileSync('src/app.css', 'utf8');
	for (const { id, theme } of looks) {
		expect(css).toContain(`./looks/${id}.css`);
		expect(readFileSync(`src/looks/${id}.css`, 'utf8')).toContain(`[data-look='${id}']`);
		expect(themes.map((t) => t.id)).toContain(theme);
	}
});

it('falls back to the default look', () => {
	expect(['ring', 'gone', '', null].map(known)).toEqual(['ring', 'pass', 'pass', 'pass']);
});

it('brings its own colours, but leaves those somebody chose', () => {
	expect(themeAfter('pass', 'ring', 'petrol')).toBe('violet');
	expect(themeAfter('ring', 'lines', 'violet')).toBe('blue');
	expect(themeAfter('pass', 'ring', 'forest')).toBe('forest');
});
