<script lang="ts" module>
	import type { Question } from '#lib/components/Ask.svelte';
	import type { Change } from './weighing.svelte.js';

	/** A question before something that may change rights; it says what it does to them. */
	export interface WeighedQuestion extends Omit<Question, 'go'> {
		change: Change;
		go: (seen: bigint) => unknown;
	}
</script>

<script lang="ts">
	import Ask from '#lib/components/Ask.svelte';
	import Effect from './Effect.svelte';
	import { Weighing } from './weighing.svelte.js';

	let {
		question = $bindable(),
		groups,
		here = ''
	}: { question: WeighedQuestion | null; groups: Map<string, string>; here?: string } = $props();

	const weighing = new Weighing(() => question?.change ?? null);
	const shown = $derived.by((): Question | null => {
		if (!question) return null;
		const { title, text, button, go } = question;
		return { title, text, button, go: () => go(weighing.seen) };
	});
</script>

<Ask bind:question={() => shown, () => (question = null)} wait={!weighing.ready}>
	<Effect {weighing} {groups} {here} />
</Ask>
