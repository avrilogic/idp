<script lang="ts" generics="T">
	// The frame of a page for administrators: title, what is loaded, or why not.
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import { onMount, type Snippet } from 'svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import type { Loaded } from './loaded.svelte.js';

	let {
		title,
		text,
		loaded,
		back,
		sign,
		badges,
		actions,
		top,
		children
	}: {
		title: string;
		/** Below the title. */
		text?: string | ((value: T) => string);
		loaded: Loaded<T>;
		/** The list this belongs to. */
		back?: { href: string; text: string };
		/** Before the title: a face or the sign of a program. */
		sign?: Snippet<[T]>;
		badges?: Snippet<[T]>;
		actions?: Snippet;
		/** In place of title and text. */
		top?: Snippet<[T]>;
		children: Snippet<[T]>;
	} = $props();
	onMount(() => void loaded.load());
	const said = $derived(typeof text === 'string' ? text : loaded.value && text?.(loaded.value));
</script>

<svelte:head><title>{title} · Administration</title></svelte:head>

{#if top && loaded.value}
	{@render top(loaded.value)}
{:else}
	<div class="page-head">
		{#if back}<a href={back.href} class="page-back"><ArrowLeft size={16} />{back.text}</a>{/if}
		{#if loaded.value}{@render sign?.(loaded.value)}{/if}
		<div class="page-title">
			<h1>{title}</h1>
			{#if loaded.value && badges}<div class="page-badges">{@render badges(loaded.value)}</div>{/if}
			{#if said}<p>{said}</p>{/if}
		</div>
		{#if actions}<div class="page-acts">{@render actions()}</div>{/if}
	</div>
{/if}

{#if loaded.value}
	{@render children(loaded.value)}
{:else if loaded.error}
	<div class="grid justify-items-start gap-3">
		<p class="text-sm text-muted-foreground">{loaded.error}</p>
		<Button variant="outline" size="sm" onclick={loaded.load}>Try again</Button>
	</div>
{:else}
	<Skeleton class="h-48 w-full" />
{/if}
