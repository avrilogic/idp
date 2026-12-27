import { describe, expect, it } from 'vitest';
import { afterSignIn, answeredThere, waitingRequest } from './next.js';
import { problem } from './problems.js';

const HERE = 'https://id.example.test';

describe('the request that waits', () => {
	const request = '/oauth/authorize?client_id=wiki&request_uri=urn%3Aietf%3Aparams%3Aoauth%3Arequest_uri%3Ax';

	it('is one of this service', () => {
		expect(waitingRequest(request, HERE)).toBe(request);
		expect(afterSignIn(request, HERE)).toBe(request);
		expect(answeredThere(request, HERE)).toBe(request);
		const app = '/agents/authorize?client_id=https%3A%2F%2Fapp.example.test%2Fclient.json';
		expect(answeredThere(app, HERE)).toBe(app);
		expect(waitingRequest(app, HERE), 'no program').toBeNull();
	});

	it('is nothing else', () => {
		for (const next of [
			null,
			'',
			'/',
			'/account',
			'/oauth/authorize/../logout',
			'/oauth/logout',
			'//evil.test/oauth/authorize',
			'/\\evil.test/oauth/authorize',
			'https://evil.test/oauth/authorize',
			'javascript:alert(1)'
		]) {
			expect(waitingRequest(next, HERE), String(next)).toBeNull();
			expect(answeredThere(next, HERE), String(next)).toBeNull();
		}
	});
});

describe('the page for what cannot be answered', () => {
	it('never shows a text from the address', () => {
		expect(problem('request-over').title).toBe('This sign-in is over');
		for (const reason of [null, '', 'Call +49 …', 'toString', '__proto__']) {
			expect(problem(reason).title, String(reason)).toBe('Something is missing');
		}
	});
});
