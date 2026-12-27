/** A curve of the pattern: radius, height of its waves, how many, how often it is turned. */
export type Curve = [radius: number, height: number, waves: number, turns: number];

const cut = (n: number) => Number(n.toFixed(2));

/** The path of a closed wave around the middle. */
export function wave([radius, height, waves]: Curve): string {
	const n = waves * 6;
	const p = Array.from({ length: n }, (_, i) => {
		const angle = (i / n) * 2 * Math.PI;
		const r = radius + height * Math.sin(waves * angle);
		return [r * Math.cos(angle), r * Math.sin(angle)] as const;
	});
	const at = (i: number) => p[(i + n) % n]!;
	let path = `M${cut(p[0]![0])} ${cut(p[0]![1])}`;
	for (let i = 0; i < n; i++) {
		const [before, from, to, after] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
		const c = [0, 1].map((k) => from[k]! + (to[k]! - before[k]!) / 6);
		const d = [0, 1].map((k) => to[k]! - (after[k]! - from[k]!) / 6);
		path += `C${[...c, ...d, ...to].map(cut).join(' ')}`;
	}
	return path + 'Z';
}
