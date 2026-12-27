<script lang="ts">
	// Who may use a program.
	import { Button } from '#lib/components/ui/button/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import type { Group } from '#lib/gen/idp/v1/people_pb.js';
	import type { Access } from '#lib/gen/idp/v1/program_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Choices from './Choices.svelte';
	import Effect from './Effect.svelte';
	import { groupNames } from './names.js';
	import PeoplePicker from './PeoplePicker.svelte';
	import { Weighing } from './weighing.svelte.js';

	let {
		id: program,
		roles,
		access,
		groups,
		people,
		busy,
		save
	}: {
		/** The program. */
		id: string;
		/** Whether it has any; they let in as well. */
		roles: boolean;
		access: Access;
		groups: Group[];
		/** Those who are named in it. */
		people: { id: string; name: string; email: string }[];
		busy: boolean;
		save: (access: { everybody: boolean; peopleIds: string[]; groupIds: string[] }, seen: bigint) => Promise<boolean>;
	} = $props();
	const id = $props.id();

	// It is made anew for every version of the program.
	// svelte-ignore state_referenced_locally
	let [everybody, peopleIds, groupIds] = $state([access.everybody, access.peopleIds, access.groupIds]);
	const same = (a: string[], b: string[]) => [...a].sort().join() === [...b].sort().join();
	const changed = $derived(everybody !== access.everybody || !same(peopleIds, access.peopleIds) || !same(groupIds, access.groupIds));
	const next = $derived({ everybody, peopleIds: everybody ? [] : peopleIds, groupIds });
	const weighing = new Weighing(() => (changed ? { case: 'setAccess', value: { id: program, access: next } } : null));
</script>

<Section id="access" title="Who may use it" text={roles ? 'Whoever has a role there may use it too. Whoever may not any more is signed out there at once.' : 'Whoever may not any more is signed out there at once.'}>
	<div class="grid gap-5">
		<RadioGroup.Root aria-label="Who may use it" disabled={busy} bind:value={() => (everybody ? 'all' : 'some'), (v) => (everybody = v === 'all')}>
			<div class="flex items-center gap-2">
				<RadioGroup.Item id="{id}-some" value="some" /><Label for="{id}-some" class="font-normal">Only these groups and people</Label>
			</div>
			<div class="flex items-center gap-2">
				<RadioGroup.Item id="{id}-all" value="all" /><Label for="{id}-all" class="font-normal">Everybody with an account here</Label>
			</div>
		</RadioGroup.Root>

		<div class="grid gap-2">
			<h3 class="text-sm font-medium">Groups</h3>
			<p class="text-xs text-muted-foreground">The program is told who is in these groups, and of no others.</p>
			{#if groups.length}
				<Choices label="Groups" all={groups} bind:chosen={groupIds} disabled={busy} />
			{:else}
				<p class="text-sm text-muted-foreground">There are none yet.</p>
			{/if}
		</div>
		{#if !everybody}
			<div class="grid gap-2">
				<h3 class="text-sm font-medium">Single people</h3>
				<PeoplePicker bind:chosen={peopleIds} known={people} disabled={busy} />
			</div>
			{#if !groupIds.length && !peopleIds.length}
				<p class="text-sm text-muted-foreground">{roles ? 'Without a role, nobody may use it now.' : 'Nobody may use it now.'}</p>
			{/if}
		{/if}
		<Effect {weighing} groups={groupNames(groups)} here={program} />
		<Button
			class="justify-self-start"
			size="sm"
			disabled={!changed || busy || !weighing.ready}
			onclick={async () => (await save(next, weighing.seen)) || weighing.renew()}>Save who may use it</Button
		>
	</div>
</Section>
