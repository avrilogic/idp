import type { MessageInitShape } from '@bufbuild/protobuf';
import { confirm } from '../account/confirm.svelte.js';
import { errorText, rights } from '../api.js';
import type { WeighRequestSchema, WeighResponse } from '../gen/idp/v1/rights_pb.js';

/** A call that changes rights, as it would be made. */
export type Change = NonNullable<MessageInitShape<typeof WeighRequestSchema>['change']>;

/**
 * Asks what a change would do while somebody is still choosing. Effect.svelte
 * shows it; the change itself is made with `seen`, so that it is refused if
 * rights are not what they were (US6.4).
 */
export class Weighing {
	/** The last answer; it stays while the next one is on its way. */
	answer = $state.raw<WeighResponse | null>(null);
	error = $state('');
	/** Whether there is a change at all. */
	asked = $state(false);
	/** Whether the answer is the one for the change as it is now. */
	ready = $state(false);
	private again = $state(0);

	/** `change` is asked again whenever something in it changes; null: nothing is chosen yet. */
	constructor(change: () => Change | null) {
		$effect(() => {
			const wanted = change();
			void this.again;
			let late = false;
			this.asked = !!wanted;
			this.ready = false;
			this.error = '';
			if (!wanted) {
				this.answer = null;
				return;
			}
			const soon = setTimeout(async () => {
				try {
					const answer = await confirm.around(() => rights.weigh({ change: wanted }));
					if (late) return;
					this.answer = answer;
					this.ready = true;
				} catch (err) {
					if (late) return;
					this.answer = null;
					this.error = errorText(err);
				}
			}, 120);
			return () => {
				late = true;
				clearTimeout(soon);
			};
		});
	}

	/** For the change: the state that the answer is about. */
	get seen(): bigint {
		return this.answer?.seen ?? 0n;
	}

	/** After a refusal: the same question for what is there now. */
	renew = () => void this.again++;
}
