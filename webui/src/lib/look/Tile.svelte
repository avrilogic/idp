<script lang="ts">
	// The sign of a program: its icon, or the first letter of its name.
	import { icons, signOf } from './icons.js';
	import type { Program } from './way.js';

	let { program, size = 40 }: { program: Program; size?: number } = $props();
	const Icon = $derived(icons[program.icon]);
</script>

<span class="tile" style="--size: {size}px; --sign: var(--chart-{signOf(program.id)})" aria-hidden="true">
	{#if Icon}<Icon />{:else}{[...program.name][0]?.toUpperCase()}{/if}
</span>
