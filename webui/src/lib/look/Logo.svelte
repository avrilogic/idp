<script lang="ts">
	import { frames } from './frames.js';
	import { look } from './look.svelte.js';

	let { size = 26 }: { size?: number } = $props();
	const { Mark } = $derived(frames[look.id]);
</script>

<span class="logo"><Mark {size} />idp</span>
