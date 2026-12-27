<script lang="ts">
	// Which programs have not confirmed yet that somebody is signed out there.
	import { when } from '#lib/format.js';
	import type { Overview } from './overview.svelte.js';

	let { overview }: { overview: Overview } = $props();

	// Most confirm within a second.
	const PAUSE = 1500;
	const some = $derived(overview.unheard.length > 0);
	$effect(() => {
		if (!some) return;
		// What cannot be asked is asked again; the page says so when it is loaded.
		const timer = setInterval(() => overview.loadUnheard().catch(() => {}), PAUSE);
		return () => clearInterval(timer);
	});
</script>

<div role="status">
	{#each overview.unheard as u (u.programName)}
		<p class="map-hint">
			{#if u.silentSince}
				{u.programName} has not been reached since {when(u.silentSince)}. If you were signed in there, it stops within 24 hours.
			{:else}
				{u.programName} is being told that you are signed out.
			{/if}
		</p>
	{/each}
</div>
