<script lang="ts">
	// An i that is a person.
	let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size * 0.55} height={size * 1.1} viewBox="0 0 16 32" aria-hidden="true">
	<circle cx="8" cy="7" r="6.6" fill="var(--dot)" />
	<path d="M1.4 21a6.6 5.6 0 0 1 13.2 0V32H1.4z" fill="var(--pop)" />
</svg>
