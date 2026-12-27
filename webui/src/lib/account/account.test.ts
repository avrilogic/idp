import { describe, expect, it } from 'vitest';
import { browserName } from './browser.js';
import { afterSignIn } from './next.js';

describe('the page after signing in', () => {
	const origin = 'https://id.example.test';
	it.each(['/account', '/account?x=1#devices', '/'])('is %s', (next) => {
		expect(afterSignIn(next, origin)).toBe(next);
	});
	it.each([
		null,
		'',
		'account',
		'https://evil.test/',
		'//evil.test/',
		'/\\evil.test/',
		'/\t/evil.test/',
		'javascript:alert(1)',
		'/signin?next=/signin'
	])('is never %j', (next) => {
		expect(afterSignIn(next, origin)).toBe('/');
	});
});

it.each([
	['Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:145.0) Gecko/20100101 Firefox/145.0', 'Firefox on Windows'],
	['Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0', 'Edge on Windows'],
	['Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36', 'Chrome on Android'],
	['Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1', 'Safari on iOS'],
	['curl/8.17.0', 'Unknown browser'],
	['', 'Unknown browser']
])('%s', (userAgent, name) => {
	expect(browserName(userAgent)).toBe(name);
});
