// The order matters: Edge and Opera also say Chrome, Chrome also says Safari.
const BROWSERS = [
	[/\bEdgA?\//, 'Edge'],
	[/\bOPR\//, 'Opera'],
	[/\b(Firefox|FxiOS)\//, 'Firefox'],
	[/\b(Chrome|CriOS)\//, 'Chrome'],
	[/\bSafari\//, 'Safari']
] as const;
const SYSTEMS = [
	[/\b(iPhone|iPad)\b/, 'iOS'],
	[/\bAndroid\b/, 'Android'],
	[/\bWindows\b/, 'Windows'],
	[/\bMac OS X\b/, 'macOS'],
	[/\bLinux\b/, 'Linux']
] as const;

/** A name for what a browser calls itself, e.g. "Firefox on Windows". */
export function browserName(userAgent: string): string {
	const find = (list: readonly (readonly [RegExp, string])[]) => list.find(([says]) => says.test(userAgent))?.[1];
	const [browser, system] = [find(BROWSERS), find(SYSTEMS)];
	if (browser && system) return `${browser} on ${system}`;
	return browser ?? system ?? 'Unknown browser';
}
