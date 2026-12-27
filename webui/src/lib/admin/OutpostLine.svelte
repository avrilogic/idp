<script lang="ts">
	// The line that joins an outpost, shown once, until the outpost has used it.
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { errorText, outpost } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Spinner } from '#lib/components/ui/spinner/index.js';
	import type { Outpost } from '#lib/gen/idp/v1/outpost_pb.js';
	import Copy from './Copy.svelte';

	let { id, line, joined }: { /** Of the outpost. */ id: string; line: string; joined: () => unknown } = $props();

	/** Milliseconds between two looks. */
	const PACE = 2000;
	let now = $state.raw<Outpost | undefined>();
	/** Why it does not look any more. */
	let stopped = $state('');
	/** A line is gone when it is used, or when its time is over. */
	let over = $state(false);

	async function look() {
		const { outposts } = await outpost.listOutposts({});
		const next = outposts.find((o) => o.id === id);
		const was = now;
		now = next;
		if (next?.lineEndsAt) return;
		// Whoever has joined anew has another time than before.
		if (next?.joinedAt && (!was || next.joinedAt.seconds !== was.joinedAt?.seconds)) await joined();
		else over = true;
	}
	const again = async () => {
		try {
			await confirm.around(look);
			stopped = '';
		} catch (err) {
			stopped = errorText(err);
		}
	};
	// It asks no question by itself: when idp wants to know again who it is, it stops and says so.
	$effect(() => {
		if (stopped || over) return;
		const timer = setInterval(() => {
			if (!document.hidden) look().catch((err) => (stopped = errorText(err)));
		}, PACE);
		return () => clearInterval(timer);
	});
</script>

{#if over}
	<p role="alert" class="text-sm">The line does not work any more, and no outpost has used it. Make another one on the page of the outpost.</p>
{:else}
	<div class="grid gap-4">
		<p class="text-sm">Give this line to the outpost. It is shown only now, and works once, for 15 minutes.</p>
		<dl class="rounded-md border px-3"><Copy label="Line" value={line} /></dl>
		<details class="text-sm">
			<summary class="cursor-pointer text-muted-foreground">Where does it go?</summary>
			<p class="mt-2">
				Into the setting IDP_OUTPOST_LINE of the outpost, in single quotes. The outpost is idp itself, started as <code>idp outpost</code> beside your reverse
				proxy (docu/outposts.md). Once it has joined, it does not need the line any more.
			</p>
		</details>
		{#if stopped}
			<p role="alert" class="text-sm">This page does not look any more whether it has joined: {stopped}</p>
			<Button class="justify-self-start" size="sm" onclick={again}>Look again</Button>
		{:else}
			<p role="status" class="flex items-center gap-2 text-sm text-muted-foreground"><Spinner /> Waiting for the outpost. This page goes on by itself.</p>
		{/if}
	</div>
{/if}
