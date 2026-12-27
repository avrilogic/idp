// T10: nobody learns by the clock who has an account (FR-031).
import { Code } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { Browser, guess, newAccount, refused, signedIn } from './client.js';

it('takes as long whether there is an account or not', async () => {
	const [here, rests] = [await newAccount(), await newAccount()];
	await guess(rests.email, 101);
	const cases = [
		() => ({ ...here, password: 'x' }),
		() => ({ email: `p-${crypto.randomUUID()}@example.test`, password: 'x' }),
		() => rests
	];
	const times: number[][] = [[], [], []];
	for (let i = 0; i < 25; i++) {
		// All of them at once, so that they meet the same machine.
		await Promise.all(
			[...cases, ...cases].map(async (who, n) => {
				const b = new Browser();
				const { attempt } = await b.signIn.beginAttempt({});
				const start = performance.now();
				await refused(b.signIn.tryPassword({ ...who(), attempt }), Code.Unauthenticated);
				times[n % 3]!.push(performance.now() - start);
			})
		);
	}
	const [wrong = 0, unknown = 0, resting = 0] = times.map((all) => all.sort((a, b) => a - b)[25]);
	const all = `wrong ${wrong} ms, unknown ${unknown} ms, rests ${resting} ms`;
	expect(Math.abs(unknown / wrong - 1), all).toBeLessThan(0.1);
	expect(Math.abs(resting / wrong - 1), all).toBeLessThan(0.1);
	// The right password was the resting one all the time.
	await refused(signedIn(rests), Code.Unauthenticated);
}, 40_000);
