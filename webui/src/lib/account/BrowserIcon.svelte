<script lang="ts">
	import Laptop from '@lucide/svelte/icons/laptop';
	import Smartphone from '@lucide/svelte/icons/smartphone';

	let { userAgent, size = 19 }: { userAgent: string; size?: number } = $props();
	// Tablets say one or the other.
	const Icon = $derived(/\b(iPhone|iPad|Android|Mobile)\b/.test(userAgent) ? Smartphone : Laptop);
</script>

<Icon {size} />
