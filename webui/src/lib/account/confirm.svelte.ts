import type { CallOptions } from '@connectrpc/connect';
import { actOf, factor, wantsProof } from '../api.js';
import type { Factors } from '../gen/idp/v1/factor_pb.js';
import { session } from '../session.svelte.js';

/** What somebody is asked. */
interface Question {
	/** What the person can answer with. */
	factors: Factors;
	/** The one act to confirm; without it, that it is them. */
	act?: { number: string; what: string };
}

/**
 * Asks somebody who is signed in to prove again that it is them, or to confirm
 * one act, when a call wants it. ConfirmDialog.svelte shows it.
 */
class Confirm {
	/** Null while nobody is asked. */
	asked = $state<Question | null>(null);
	private answer: ((confirmed: boolean) => void) | undefined;

	/**
	 * Makes a call and, once the person has confirmed, makes it again. A call
	 * that may have to be confirmed for itself passes `how` on and says `what`
	 * it does, as in "Make Ada an administrator".
	 */
	async around<T>(call: (how: CallOptions) => Promise<T>, what = ''): Promise<T> {
		let how: CallOptions = {};
		for (let questions = 0; ; questions++) {
			try {
				return await call(how);
			} catch (err) {
				const number = actOf(err);
				if (questions === 2 || (!number && !wantsProof(err))) throw err;
				if (number) how = { headers: { 'idp-act': number } };
				await this.ask(number ? { number, what } : undefined);
			}
		}
	}

	private async ask(act: Question['act']) {
		const who = session.me?.id;
		const { factors } = await factor.getFactors({});
		const confirmed = await new Promise<boolean>((answer) => {
			this.answer = answer;
			this.asked = { factors: factors!, act };
		});
		if (!confirmed) throw new Error('Nothing was changed.');
		if (act) return;
		// A passkey of somebody else signs that person in.
		await session.load();
		if (session.me?.id !== who) throw new Error('You are signed in with another account now. Nothing was changed.');
	}

	done(confirmed: boolean) {
		this.asked = null;
		this.answer?.(confirmed);
		this.answer = undefined;
	}
}

export const confirm = new Confirm();
