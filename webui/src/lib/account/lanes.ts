/** How the lines of the map leave the person: curves for SVG, in pixels. */

/** Height of a line and where in it the track runs (`.map` in looks/base.css). */
export const LINE = 92;
const TRACK = 66;
/** Width of the picture beside the person. */
export const FAN = 146;

/** Where the person stands, from the top. */
export const middle = (lines: number): number => (LINE * lines) / 2 + 20;

/** To the right: slanted, and first straight up or down where that is too short. */
export function across(line: number, lines: number): string {
	const [y, mid] = [line * LINE + TRACK, middle(lines)];
	const s = Math.sign(y - mid);
	const far = Math.abs(y - mid);
	if (far < 8) return `M26 ${mid}H60L${60 + far} ${y}H${FAN}`;
	const slant = Math.min(far, LINE);
	const bend = y - s * slant;
	return `M26 ${mid}H40Q46 ${mid} 46 ${mid + s * 6}V${bend + s * 6}L${34 + slant} ${y - s * 6}Q${40 + slant} ${y} ${50 + slant} ${y}H${FAN}`;
}

/** Upright: where the lanes are, and how wide and high the picture is. */
export function yard(lines: number) {
	const gap = lines > 3 ? 30 : 42;
	const half = ((lines - 1) * gap) / 2;
	const you = Math.max(31, half + 13);
	const lanes = Array.from({ length: lines }, (_, i) => you - half + i * gap);
	return { lanes, you, width: Math.max(62, 2 * you), height: Math.max(74, half + 46) };
}

/** Downwards, to the middle of a lane. */
export function down(lane: number, you: number, height: number): string {
	const far = Math.abs(lane - you);
	if (far < 3) return `M${you} 26V${height}`;
	const s = Math.sign(lane - you);
	return `M${you} 26L${lane - s * 5} ${21 + far}Q${lane} ${26 + far} ${lane} ${34 + far}V${height}`;
}
