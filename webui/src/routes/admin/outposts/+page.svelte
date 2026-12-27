<script lang="ts">
	import DoorClosedLocked from '@lucide/svelte/icons/door-closed-locked';
	import { outpost } from '#lib/api.js';
	import { count } from '#lib/admin/access.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { stateOf } from '#lib/admin/outposts.js';
	import Page from '#lib/admin/Page.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import Section from '#lib/look/Section.svelte';

	const loaded = new Loaded(() => outpost.listOutposts({}));
</script>

<Page title="Outposts" text="For apps without a login of their own. An outpost stands beside a reverse proxy and signs people in before the app." {loaded}>
	{#snippet actions()}
		<Button href="/admin/outposts/new">Add an outpost</Button>
	{/snippet}
	{#snippet children({ outposts })}
		<Section id="outposts" title={count(outposts.length, 'outpost', 'outposts')} text="One for each reverse proxy. The hosts that it guards are programs, and you say there who may use them.">
			{#if outposts.length}
				<ul class="rows">
					{#each outposts as o (o.id)}
						{@const state = stateOf(o)}
						<li class="with-more goes">
							<span class={['row-icon', state.tone]}><DoorClosedLocked /></span>
							<div><b><a href="/admin/outposts/{o.id}">{o.name}</a></b><small>{state.text}</small></div>
							<div class="chips">
								{#each o.hosts as h (h.programId)}<span class="chip">{h.name}</span>{:else}<span class="aside">Guards nothing yet</span>{/each}
							</div>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="quiet">None yet. Whoever has an app without a login behind nginx, Caddy or Traefik needs one.</p>
			{/if}
		</Section>
	{/snippet}
</Page>
