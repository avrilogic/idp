<script lang="ts">
	// A ring of parts around somebody.
	import type { Snippet } from 'svelte';
	import type { Part } from '#lib/account/protection.js';

	let { parts, size, line, children }: { parts: Part['state'][]; size: number; line: number; children: Snippet } = $props();

	const radius = $derived(50 - line / 2);
	const around = $derived(2 * Math.PI * radius);
	const part = $derived(around / parts.length);
	const gap = $derived(line * 2.1);
</script>

<div class="halo" style="--halo: {size}px">
	<svg viewBox="0 0 100 100" aria-hidden="true">
		{#each parts as state, i (i)}
			<circle class={state} cx="50" cy="50" r={radius} stroke-width={line} stroke-dasharray="{part - gap} {around - part + gap}" stroke-dashoffset={-(i * part + gap / 2)} />
		{/each}
	</svg>
	{@render children()}
</div>
