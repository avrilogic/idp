<script lang="ts">
	// An open ring with a dot: a person inside a closed circle.
	let { size = 26 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
	<circle cx="16" cy="16" r="12.5" fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="round" stroke-dasharray="15.63 4" transform="rotate(-81 16 16)" />
	<circle cx="16" cy="16" r="4.6" fill="currentColor" />
</svg>
