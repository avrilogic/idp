<script lang="ts">
	// The ring: each part is one thing that is watched.
	import Check from '@lucide/svelte/icons/check';
	import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
	import type { BoardProps } from '../way.js';
	import Ring from './Ring.svelte';

	let { name, host, good, title, text, figures, watched }: BoardProps = $props();
</script>

<section class="r-hero r-board">
	<Ring parts={watched} size={132} line={6}>
		<span class={['r-sign', !good && 'low']}>{#if good}<Check size={52} strokeWidth={2.25} />{:else}<TriangleAlert size={46} strokeWidth={2} />{/if}</span>
	</Ring>
	<div>
		<p class="r-place">{name} · {host}</p>
		<h1>{title}</h1>
		<p>{text}</p>
	</div>
	<ul>
		{#each figures as f (f.what)}<li><a href={f.href}><b>{f.n}</b> <span>{f.what}</span></a></li>{/each}
	</ul>
</section>
