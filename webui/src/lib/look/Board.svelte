<script lang="ts">
	// The top of the first page of the administration.
	import { frames } from './frames.js';
	import { look } from './look.svelte.js';
	import type { BoardProps } from './way.js';

	let props: BoardProps = $props();
	const { Board } = $derived(frames[look.id]);
</script>

<Board {...props} />
