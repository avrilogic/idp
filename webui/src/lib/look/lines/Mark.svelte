<script lang="ts">
	// Two stops on a line with a bend.
	let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 32 32" fill="none" stroke="currentColor" aria-hidden="true">
	<path d="M7 25h5.2a4 4 0 0 0 2.9-1.2L22 12" stroke-width="4.4" stroke-linecap="round" />
	<circle cx="7.5" cy="25" r="3.6" fill="currentColor" stroke="none" />
	<circle cx="23.5" cy="8.8" r="5.6" stroke-width="4.2" />
</svg>
