<script lang="ts">
	import Plug from '@lucide/svelte/icons/plug';
	import { pairing, people, program } from '#lib/api.js';
	import { whoMay } from '#lib/admin/access.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { when } from '#lib/format.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';

	const loaded = new Loaded(async () => {
		const [{ programs }, { groups }, { pairings, askings }] = await Promise.all([program.listPrograms({}), people.listGroups({}), pairing.listPairings({})]);
		return { programs, pairings, askings, groups: new Map(groups.map((g) => [g.id, g.name])) };
	});
</script>

<Page title="Programs" text="Where people sign in with their account here." {loaded}>
	{#snippet actions()}
		<Button href="/admin/programs/new">Add a program</Button>
	{/snippet}
	{#snippet children({ programs, pairings, askings, groups })}
		{#if askings.length}
			<Section id="asking" title="They ask to be connected" text="Each shows a code on its own page. Type it, and you see more. The names are what they call themselves.">
				<ul class="rows">
					{#each askings as a (a.id)}
						<li>
							<span class="row-icon todo"><Plug /></span>
							<!-- On a phone the buttons stand below. -->
							<div class="max-sm:col-span-2">
								<b>{a.host}</b>
								<small>“{a.name}” · from {a.from} · since {when(a.askedAt)}</small>
							</div>
							<div class="flex gap-2 max-sm:col-span-2 max-sm:col-start-2">
								<Button size="sm" href="/admin/connect">Type its code</Button>
								<Button variant="outline" size="sm" disabled={loaded.busy} onclick={() => loaded.act(() => pairing.refuse({ id: a.id }), 'Refused. The program hears it and stops asking.')} aria-label="Refuse {a.host}">Refuse</Button>
							</div>
						</li>
					{/each}
				</ul>
			</Section>
		{/if}
		{#if programs.length}
			<ul class="cards">
				{#each programs as p (p.id)}
					<li>
						<Tile program={{ id: p.id, name: p.settings?.name ?? '', icon: p.settings?.icon ?? '' }} size={46} />
						<div><a href="/admin/programs/{p.id}">{p.settings?.name}</a><small class="font-mono">{p.id}</small></div>
						<div class="chips">
							{#each whoMay(p.access, groups) as who (who)}<span class="chip">{who}</span>{:else}<span class="chip">Nobody may use it</span>{/each}
						</div>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="quiet">No programs yet. Add the first one: people then sign in to it with their account here.</p>
		{/if}
		{#if pairings.length}
			<Section id="lines" title="Open lines" text="Each connects one program, once. Withdraw what nobody needs any more.">
				<ul class="rows">
					{#each pairings as p (p.id)}
						{@const name = p.renews ? (programs.find((o) => o.id === p.renews)?.settings?.name ?? p.renews) : p.name || 'A new program'}
						<li>
							<span class="row-icon"><Plug /></span>
							<div>
								<b>{name}{p.renews && ', connected anew'}</b>
								<small>{p.host ? `Only at ${p.host}` : 'Anywhere'} · until {when(p.endsAt)}{#if p.refusedAt} · a program at another address was refused{/if}</small>
							</div>
							<Button variant="outline" size="sm" disabled={loaded.busy} onclick={() => loaded.act(() => pairing.withdraw({ id: p.id }), 'The line does not work any more')}>Withdraw</Button>
						</li>
					{/each}
				</ul>
			</Section>
		{/if}
	{/snippet}
</Page>
