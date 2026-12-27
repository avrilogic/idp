<script lang="ts">
	// Other services to go on with, below the page's own way.
	import { Button } from '#lib/components/ui/button/index.js';
	import type { Upstream } from '#lib/gen/idp/v1/signin_pb.js';
	import GoogleMark from './GoogleMark.svelte';

	let {
		upstreams,
		disabled,
		go,
		short = false
	}: {
		upstreams: Upstream[];
		disabled: boolean;
		go: (u: Upstream) => unknown;
		/** Only the name, where there is little room. */
		short?: boolean;
	} = $props();
</script>

{#each upstreams as u (u.id)}
	<Button variant="outline" {disabled} aria-label="Continue with {u.name}" onclick={() => go(u)}>
		{#if u.name === 'Google'}<GoogleMark />{/if}{short ? u.name : `Continue with ${u.name}`}
	</Button>
{/each}
