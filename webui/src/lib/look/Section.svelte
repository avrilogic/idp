<script lang="ts">
	// A part of the account page and of the administration.
	import type { Snippet } from 'svelte';

	let {
		id,
		title,
		text,
		acts,
		children
	}: { id: string; title: string; /** What it is about. */ text?: string | Snippet; acts?: Snippet; children: Snippet } = $props();
</script>

<section class="section" {id} aria-labelledby="{id}-title">
	<header>
		<h2 id="{id}-title">{title}</h2>
		{#if text}<p class="section-text">{#if typeof text === 'string'}{text}{:else}{@render text()}{/if}</p>{/if}
		{@render acts?.()}
	</header>
	<div class="section-body">{@render children()}</div>
</section>
