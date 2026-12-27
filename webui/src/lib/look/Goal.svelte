<script lang="ts">
	// Where the way ends: at a program, or at the own account.
	import Person from './Person.svelte';
	import Tile from './Tile.svelte';
	import type { Program } from './way.js';

	let { goal, size }: { goal?: Program | null; size: number } = $props();
</script>

{#if goal === null}<Person {size} />{:else}<Tile program={goal ?? { id: '', name: '', icon: '' }} {size} />{/if}
