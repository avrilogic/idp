// Looks at the pages in every look, for the tests of the looks.
import { looks } from '../../src/lib/look/looks.js';
import { themes } from '../../src/lib/themes.js';
import type { Chrome } from './chrome.js';

/**
 * Runs in the page: what is too faint, too small, cut off or beside the page,
 * in each of these colours, light and dark (FR-1007). Text on a pattern is
 * measured against the ground below it.
 */
const flaws = `(themes, within) => {
	const pen = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
	const known = new Map();
	const rgba = (color) => {
		if (!known.has(color)) {
			pen.clearRect(0, 0, 1, 1);
			pen.fillStyle = color;
			pen.fillRect(0, 0, 1, 1);
			const [r, g, b, a] = pen.getImageData(0, 0, 1, 1).data;
			known.set(color, [r, g, b, a / 255]);
		}
		return known.get(color);
	};
	const over = (a, b) => [0, 1, 2].map((i) => a[i] * a[3] + b[i] * (1 - a[3])).concat(1);
	const light = (c) => {
		const [r, g, b] = c.map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
		return 0.2126 * r + 0.7152 * g + 0.0722 * b;
	};
	const ground = (e) => {
		const layers = [];
		const r = e.getBoundingClientRect();
		for (; e; e = e.parentElement) {
			const at = e.getBoundingClientRect();
			// What is placed beside its parent does not lie on it.
			if (at.left > r.left + 1 || at.right < r.right - 1 || at.top > r.top + 1 || at.bottom < r.bottom - 1) continue;
			const c = rgba(getComputedStyle(e).backgroundColor);
			if (c[3] > 0) layers.push(c);
			if (c[3] > 0.99) break;
		}
		return layers.reverse().reduce((below, c) => over(c, below), [255, 255, 255, 1]);
	};
	const root = document.documentElement;
	const before = [root.dataset.theme, root.className];
	const found = new Set();
	const all = [...document.querySelectorAll(within + ' *')].filter((e) => {
		const r = e.getBoundingClientRect();
		// The field of the code is wider than its place, so that it never scrolls.
		return !e.closest('svg, .sr-only, .code input') && !!e.closest('[data-sonner-toaster]') === within.includes('sonner') && e.checkVisibility({ opacityProperty: true }) && r.width > 1 && r.height > 1;
	});
	const name = (e) => e.tagName.toLowerCase() + '.' + e.className;
	const says = (e) => '"' + e.textContent.trim().slice(0, 30) + '" ' + name(e);
	if (root.scrollWidth > innerWidth) found.add('the page is ' + root.scrollWidth + ' wide');
	for (const e of all) {
		const r = e.getBoundingClientRect();
		const style = getComputedStyle(e);
		if (r.right > innerWidth + 1 && !e.closest('[aria-hidden=true]')) found.add('beside the page: ' + says(e));
		// A box to tick is pressed by its label too; a row that leads somewhere, as a whole.
		const larger = e.matches('[role=checkbox], [role=radio], [role=switch], .goes a');
		if (e.matches('a, button') && !larger && (r.height < 24 || r.width < 24) && style.display !== 'inline') found.add('small: ' + says(e));
	}
	const texts = all.filter((e) => [...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim()) && !e.matches(':disabled'));
	for (const e of [...texts, ...all.filter((e) => e.matches('a, button, input'))]) {
		if (e.closest('[aria-hidden=true]')) continue;
		const r = e.getBoundingClientRect();
		for (let over = e; over !== document.body; over = over.parentElement) {
			const at = over.getBoundingClientRect();
			const cuts = getComputedStyle(over).overflowX !== 'visible' && getComputedStyle(over).display !== 'inline';
			if (cuts && (r.right > at.right + 1 || r.left < at.left - 1 || r.bottom > at.bottom + 1 || (over === e && e.scrollWidth > e.clientWidth + 1))) found.add('cut off: ' + says(e));
		}
	}
	// The colours are to change at once.
	const still = document.body.appendChild(document.createElement('style'));
	still.textContent = '* { transition: none !important }';
	for (const theme of themes) {
		for (const dark of [false, true]) {
			root.dataset.theme = theme;
			root.classList.toggle('dark', dark);
			for (const e of texts) {
				const style = getComputedStyle(e);
				const below = ground(e);
				const [a, b] = [light(over(rgba(style.color), below)), light(below)];
				const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
				const size = parseFloat(style.fontSize);
				const large = size >= 24 || (size >= 18.66 && style.fontWeight >= 700);
				if (contrast < (large ? 3 : 4.5)) found.add('contrast ' + contrast.toFixed(2) + ' in ' + theme + (dark ? ' dark' : '') + ': ' + says(e));
			}
		}
	}
	still.remove();
	[root.dataset.theme, root.className] = before;
	return [...found];
}`;

/** For pictures that others see: twice as sharp, light or dark, and an address that one can read. */
const deviceScaleFactor = Number(process.env.IDP_PICTURE_SCALE ?? 1);
export const readable = (name: string) => (process.env.IDP_PICTURES ? { email: `${name}@example.org` } : {});

export function looker(b: () => Chrome) {
	const size = (width: number, height = 900) => b().send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor, mobile: width < 700 });
	/** The whole page, as high as it is. */
	async function whole(name: string, width: number) {
		if (!process.env.IDP_PICTURES) return;
		await size(width, Math.max(width < 700 ? 780 : 800, await b().run<number>('document.documentElement.scrollHeight')));
		await b().picture(name);
		await size(width);
	}
	async function wear(look: string, address: string, until: string, mode = process.env.IDP_PICTURE_MODE) {
		if (mode) await b().run(`localStorage.setItem('mode-watcher-mode', '${mode}')`);
		await b().run(`localStorage.setItem('idp-look', '${look}'); localStorage.setItem('mode-watcher-theme', '${looks.find((l) => l.id === look)!.theme}')`);
		await b().open('about:blank');
		await b().open(address);
		await b().sees(until);
		// Fonts and everything that is asked for.
		await b().run('document.fonts.ready.then(() => new Promise((done) => setTimeout(done, 250)))');
	}
	/** What is wrong in any colour, light and dark: on the page, or in a part of it. */
	async function check(what: string, within = 'body'): Promise<string[]> {
		const found = await b().run<string[]>(`(${flaws})(${JSON.stringify(themes.map((t) => t.id))}, ${JSON.stringify(within)})`);
		return found.map((flaw) => `${what}: ${flaw}`);
	}
	return { size, whole, wear, check };
}
