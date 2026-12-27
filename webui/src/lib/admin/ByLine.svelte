<script lang="ts">
	// A new program that connects itself with one line.
	import type { Snippet } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { goto } from '$app/navigation';
	import { pairing } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import Section from '#lib/look/Section.svelte';
	import Connect from './Connect.svelte';
	import Copy from './Copy.svelte';
	import { Loaded } from './loaded.svelte.js';
	import Page from './Page.svelte';

	let { choice }: { /** Between this and doing it by hand. */ choice: Snippet } = $props();
	const loaded = new Loaded(() => pairing.listPairings({}));

	async function connected(id: string) {
		toast.success('It is connected. Now say who may use it.');
		await goto(`/admin/programs/${encodeURIComponent(id)}`);
	}
</script>

<Page title="New program" text="One line, and it is connected. Nobody carries a secret." {loaded} back={{ href: '/admin/programs', text: 'Programs' }}>
	{#snippet children({ possible, askingLine })}
		{@render choice()}
		<Section id="line" title="A line for the program" text="For programs that are made with idp-kit. All others are added by hand.">
			{#if possible}
				<Connect {connected} />
			{:else}
				<p class="quiet">
					Programs connect at an internal address, and this idp has none yet. Whoever looks after the machine sets it up (docu/configuration.md,
					“Internal address”). Until then, programs are added by hand.
				</p>
			{/if}
		</Section>
		{#if askingLine}
			<Section id="asks" title="Or it asks" text="This line is the same for every program, and no secret: whoever sets a program up for you can have it.">
				<div class="grid max-w-2xl gap-4">
					<dl class="rounded-md border px-3"><Copy label="Line" value={askingLine} /></dl>
					<p class="text-sm">The program then shows a code to its administrators, and nothing happens until you type it here.</p>
					<Button class="justify-self-start" variant="outline" size="sm" href="/admin/connect">Type a code</Button>
				</div>
			</Section>
		{/if}
	{/snippet}
</Page>
