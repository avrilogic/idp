<script lang="ts">
	// A person: their photo, their initial, or nobody in particular.
	import UserRound from '@lucide/svelte/icons/user-round';

	let { photo = '', name = '', size }: { photo?: string; name?: string; size?: number } = $props();
</script>

<span class="person" style={size ? `--size: ${size}px` : undefined} aria-hidden="true">
	{#if photo}<img src={photo} alt="" />{:else if name}{[...name][0]?.toUpperCase()}{:else}<UserRound strokeWidth={1.5} />{/if}
</span>
