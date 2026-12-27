import type { CallOptions } from '@connectrpc/connect';
import { toast } from 'svelte-sonner';
import { confirm } from '../account/confirm.svelte.js';
import { errorText } from '../api.js';

/** What a page for administrators shows, loaded with the proof that it needs. */
export class Loaded<T> {
	value = $state.raw<T | null>(null);
	error = $state('');
	busy = $state(false);
	private turn = 0;

	constructor(private get: () => Promise<T>) {}

	load = async () => {
		const turn = ++this.turn;
		try {
			const value = await confirm.around(this.get);
			if (turn !== this.turn) return; // somebody has typed on
			this.value = value;
			this.error = '';
		} catch (err) {
			if (turn === this.turn) this.error = errorText(err);
		}
	};

	/** Makes a change and shows what has become of it; for a form, which shows a refusal itself. */
	save = async <R>(call: (how: CallOptions) => Promise<R>, said: string, what?: string): Promise<R> => {
		const answer = await confirm.around(call, what);
		toast.success(said);
		await this.load();
		return answer;
	};

	/** The same for a button. */
	act = async (call: (how: CallOptions) => Promise<unknown>, said: string, what?: string): Promise<boolean> => {
		this.busy = true;
		try {
			await this.save(call, said, what);
			return true;
		} catch (err) {
			toast.error(errorText(err));
			await this.load();
			return false;
		} finally {
			this.busy = false;
		}
	};
}
