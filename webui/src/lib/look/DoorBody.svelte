<script lang="ts">
	// What stands behind every door: the title, what went wrong, the form.
	import type { Snippet } from 'svelte';
	import * as Alert from '#lib/components/ui/alert/index.js';

	let { title, text, error, children }: { title: string; text?: string | Snippet; error?: string; children: Snippet } = $props();
</script>

<div class="door-body">
	<div class="door-head">
		<h1>{title}</h1>
		{#if text}<p>{#if typeof text === 'string'}{text}{:else}{@render text()}{/if}</p>{/if}
	</div>
	{#if error}
		<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
	{/if}
	{@render children()}
</div>
