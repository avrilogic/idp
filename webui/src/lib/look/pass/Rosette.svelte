<script lang="ts">
	// The pattern of banknotes: a few curves, each turned many times.
	import { wave, type Curve } from './rosette.js';

	let {
		class: className,
		curves = [
			[84, 14, 10, 7],
			[58, 20, 8, 9],
			[30, 17, 6, 10]
		],
		line = 0.45
	}: { class: string; curves?: Curve[]; line?: number } = $props();
	const id = $props.id();
</script>

<svg class={className} viewBox="-100 -100 200 200" fill="none" stroke="currentColor" stroke-width={line} aria-hidden="true">
	{#each curves as curve, i (i)}
		<defs><path id="{id}-{i}" d={wave(curve)} /></defs>
		{#each { length: curve[3] } as _, k (k)}<use href="#{id}-{i}" transform="rotate({(360 / curve[2] / curve[3]) * k})" />{/each}
	{/each}
</svg>
