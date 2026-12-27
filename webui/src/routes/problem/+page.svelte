<script lang="ts">
	import { page } from '$app/state';
	import { problem } from '#lib/account/problems.js';
	import Door from '#lib/look/Door.svelte';

	const { title, text } = $derived(problem(page.url.searchParams.get('reason')));
</script>

<Door {title} {text}>{''}</Door>
