<script lang="ts">
	// The frame of every page for people who are not signed in, or who come
	// from a program.
	import { frames } from './frames.js';
	import { look } from './look.svelte.js';
	import type { DoorProps } from './way.js';

	let props: DoorProps = $props();
	const { Door } = $derived(frames[look.id]);
</script>

<svelte:head><title>{props.title}{props.tenant && ` · ${props.tenant}`}</title></svelte:head>

<div class="door"><Door {...props} /></div>
