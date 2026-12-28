<script lang="ts">
	// A part of the account page and of the administration.
	import { onMount, type Snippet } from 'svelte';
	import { page } from '$app/state';

	let {
		id,
		title,
		text,
		acts,
		children
	}: { id: string; title: string; /** What it is about. */ text?: string | Snippet; acts?: Snippet; children: Snippet } = $props();

	// Some parts come after what is in them was loaded, too late for the browser
	// to go to the one that the address names.
	let part: HTMLElement;
	onMount(() => {
		if (page.url.hash === `#${id}`) part.scrollIntoView();
	});
</script>

<section bind:this={part} class="section" {id} aria-labelledby="{id}-title">
	<header>
		<h2 id="{id}-title">{title}</h2>
		{#if text}<p class="section-text">{#if typeof text === 'string'}{text}{:else}{@render text()}{/if}</p>{/if}
		{@render acts?.()}
	</header>
	<div class="section-body">{@render children()}</div>
</section>
