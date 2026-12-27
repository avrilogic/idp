<script lang="ts">
	// A seal made of turned ovals, as on a stamp.
	let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-width="1.9" aria-hidden="true">
	{#each [0, 45, 90, 135] as turn (turn)}<ellipse cx="16" cy="16" rx="13.6" ry="5.6" transform="rotate({turn} 16 16)" />{/each}
</svg>
