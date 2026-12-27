<script lang="ts">
	import { encode } from 'uqr';

	let { text, label }: { text: string; label: string } = $props();

	const code = $derived(encode(text, { border: 2 }));
	// One square per dark module.
	const path = $derived(
		code.data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : []))).join('')
	);
</script>

<!-- Black on white in every theme, or phones do not read it. -->
<svg viewBox="0 0 {code.size} {code.size}" role="img" aria-label={label} class="size-48 rounded-md bg-white" shape-rendering="crispEdges">
	<path d={path} fill="black" />
</svg>
