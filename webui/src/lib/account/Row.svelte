<script lang="ts">
	// A row of the lists on the account page and in the administration.
	import type { Component, Snippet } from 'svelte';

	let {
		icon: Icon,
		title,
		text,
		tone,
		mark,
		acts
	}: {
		icon: Component<{ size?: number }>;
		title: string;
		text?: string;
		/** It is well, or needs somebody. */
		tone?: 'good' | 'todo';
		/** Beside the title. */
		mark?: Snippet;
		acts?: Snippet;
	} = $props();
</script>

<li>
	<span class={['row-icon', tone]}><Icon size={21} /></span>
	<div><b>{title}{@render mark?.()}</b>{#if text}<small>{text}</small>{/if}</div>
	<div class="row-acts">{@render acts?.()}</div>
</li>
