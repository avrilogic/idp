<script lang="ts" module>
	/** A question before something that cannot be undone or puts people out. */
	export interface Question {
		title: string;
		text: string;
		button: string;
		go: () => unknown;
	}
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';

	let {
		question = $bindable(),
		wait = false,
		children
	}: { question: Question | null; /** The answer is not to be given yet. */ wait?: boolean; /** Below the text. */ children?: Snippet } = $props();
</script>

<AlertDialog.Root bind:open={() => !!question, (open) => !open && (question = null)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>{question?.title}</AlertDialog.Title>
			<AlertDialog.Description>{question?.text}</AlertDialog.Description>
		</AlertDialog.Header>
		{@render children?.()}
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action
				disabled={wait}
				onclick={() => {
					const go = question?.go;
					question = null;
					go?.();
				}}>{question?.button}</AlertDialog.Action
			>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
