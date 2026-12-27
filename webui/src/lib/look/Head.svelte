<script lang="ts">
	// The top of the account page.
	import { frames } from './frames.js';
	import { look } from './look.svelte.js';
	import type { HeadProps } from './way.js';

	let props: HeadProps = $props();
	const { Head } = $derived(frames[look.id]);
</script>

<Head {...props} />
