<script lang="ts">
	// One group: what membership gives in every program, and who is in it (US2.2).
	import UsersRound from '@lucide/svelte/icons/users-round';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { people, program, rights } from '#lib/api.js';
	import { count } from '#lib/admin/access.js';
	import AskWeighed, { type WeighedQuestion } from '#lib/admin/AskWeighed.svelte';
	import GroupDialog from '#lib/admin/GroupDialog.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import MayDo from '#lib/admin/MayDo.svelte';
	import { groupNames } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import Person from '#lib/look/Person.svelte';
	import Section from '#lib/look/Section.svelte';

	const id = page.params.id!;
	const loaded = new Loaded(async () => {
		const [{ groups }, found, { programs }, may, { rules }] = await Promise.all([
			people.listGroups({}),
			people.listPeople({}),
			program.listPrograms({}),
			rights.getHolderRights({ who: { case: 'groupId', value: id } }),
			rights.listRules({})
		]);
		const group = groups.find((g) => g.id === id);
		if (!group) throw new Error('This group does not exist any more.');
		return {
			group,
			groups: groupNames(groups),
			inIt: found.people.filter((p) => p.groupIds.includes(id)),
			may: may.programs,
			rules: new Map(rules.map((r) => [r.rule!.id, r.rule!.name])),
			icons: new Map(programs.map((p) => [p.id, p.settings?.icon ?? '']))
		};
	});
	let naming = $state<{ id?: string; name: string } | null>(null);
	let question = $state<WeighedQuestion | null>(null);

	const save = (id: string | undefined, name: string) => loaded.save(() => people.renameGroup({ id, name }), 'Group saved');
	const remove = (name: string) =>
		(question = {
			title: `Remove the group “${name}”?`,
			text: 'What it gives, its people lose at once. The people stay.',
			button: 'Remove',
			change: { case: 'removeGroup', value: { id } },
			go: async (seen) => {
				const removed = await loaded.act((how) => people.removeGroup({ id, seen }, how).then(() => goto('/admin/groups')), 'Group removed', `Remove the group “${name}”`);
				if (removed) loaded.value = null;
			}
		});
</script>

<Page title={loaded.value?.group.name ?? 'Group'} text={(v) => count(v.group.members, 'person', 'people')} {loaded} back={{ href: '/admin/groups', text: 'Groups' }}>
	{#snippet sign()}<span class="row-icon group-sign"><UsersRound /></span>{/snippet}
	{#snippet children({ group, groups, inIt, may, rules, icons })}
		<div class="two">
			<MayDo title="What it gives" text="In every program, to whoever is in the group." programs={may} {icons} {groups} {rules} />
			<Section id="people" title="Who is in it" text="You say it on each person’s page.">
				{#if inIt.length}
					<ul class="rows">
						{#each inIt as p (p.id)}
							<li class="with-face goes"><Person name={p.name} size={42} /><div><b><a href="/admin/people/{p.id}#groups">{p.name}</a></b><small>{p.email}</small></div></li>
						{/each}
					</ul>
				{:else}
					<p class="quiet">Nobody yet.</p>
				{/if}
				{#if inIt.length < Number(group.members)}<p class="quiet">And {Number(group.members) - inIt.length} more.</p>{/if}
			</Section>
		</div>
		<div class="account-end">
			<Button variant="outline" size="sm" disabled={loaded.busy} onclick={() => (naming = group)}>Rename</Button>
			<Button variant="destructive" size="sm" disabled={loaded.busy} onclick={() => remove(group.name)}>Remove this group</Button>
		</div>
	{/snippet}
</Page>

<GroupDialog bind:group={naming} {save} />
<AskWeighed bind:question groups={loaded.value?.groups ?? new Map()} />
