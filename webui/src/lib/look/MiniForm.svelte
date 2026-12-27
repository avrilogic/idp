<script lang="ts">
	// Two fields and a button, for the pictures of the picker.
	let { x, y, width }: { x: number; y: number; width: number } = $props();
</script>

{#each [0, 1, 2] as i (i)}<rect {x} y={y + i * 12} {width} height="7" rx="2.5" fill={i === 2 ? 'var(--primary)' : 'var(--border)'} />{/each}
