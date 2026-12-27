<script lang="ts">
	import UsersRound from '@lucide/svelte/icons/users-round';
	import { people, program, rights } from '#lib/api.js';
	import { count } from '#lib/admin/access.js';
	import GroupDialog from '#lib/admin/GroupDialog.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';

	const loaded = new Loaded(async () => {
		const [{ groups }, { programs }, all] = await Promise.all([people.listGroups({}), program.listPrograms({}), rights.listRights({})]);
		const roles = new Set(all.programs.flatMap((p) => p.grants.map((g) => `${p.programId} ${g.holder?.who.value}`)));
		const opens = (id: string) => programs.filter((p) => p.access?.groupIds.includes(id) || roles.has(`${p.id} ${id}`));
		return groups.map((g) => ({ ...g, programs: opens(g.id) }));
	});
	let naming = $state<{ id?: string; name: string } | null>(null);

	const save = (id: string | undefined, name: string) =>
		loaded.save<unknown>(() => (id ? people.renameGroup({ id, name }) : people.addGroup({ name })), 'Group saved');
</script>

<Page title="Groups" text="With a group you let several people into a program at once, and give them a role there." {loaded}>
	{#snippet actions()}
		<Button onclick={() => (naming = { name: '' })}>Add a group</Button>
	{/snippet}
	{#snippet children(groups)}
		<Section id="groups" title={count(groups.length, 'group', 'groups')} text="Who is in it, you say on each person’s page; what it gives, on the overview or at the program.">
			{#if groups.length}
				<ul class="rows">
					{#each groups as g (g.id)}
						<li class="with-more goes">
							<span class="row-icon"><UsersRound /></span>
							<div><b><a href="/admin/groups/{g.id}">{g.name}</a></b><small>{count(g.members, 'person', 'people')}</small></div>
							<div class="chips">
								{#each g.programs as p (p.id)}
									<span role="img" title={p.settings?.name} aria-label="Opens {p.settings?.name}">
										<Tile program={{ id: p.id, name: p.settings?.name ?? '', icon: p.settings?.icon ?? '' }} size={32} />
									</span>
								{:else}
									<span class="aside">Opens no program yet</span>
								{/each}
							</div>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="quiet">No groups yet.</p>
			{/if}
		</Section>
	{/snippet}
</Page>

<GroupDialog bind:group={naming} {save} />
