<script lang="ts">
	// A new version of a program by which somebody would get more (US4.2).
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { people, program, rights } from '#lib/api.js';
	import Actions from '#lib/admin/Actions.svelte';
	import Effect from '#lib/admin/Effect.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { groupNames } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import { Weighing } from '#lib/admin/weighing.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { when } from '#lib/format.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';

	const id = page.params.id!;
	const here = `/admin/programs/${id}`;
	const loaded = new Loaded(async () => {
		const [found, { groups }, { programs }] = await Promise.all([program.getProgram({ id }), people.listGroups({}), rights.listRights({ programId: id })]);
		return { settings: found.program!.settings!, groups: groupNames(groups), version: programs[0]!.version, waiting: programs[0]!.waiting };
	});
	const weighing = new Weighing(() => {
		const waiting = loaded.value?.waiting;
		return waiting ? { case: 'decideManifest', value: { programId: id, version: waiting.version, accept: true } } : null;
	});

	async function decide(accept: boolean) {
		const { settings, waiting } = loaded.value!;
		const { version } = waiting!;
		const done = await loaded.act(
			(how) => rights.decideManifest({ programId: id, version, accept, seen: accept ? weighing.seen : 0n }, how),
			accept ? `Version ${version} counts now` : `Version ${version} goes on waiting`,
			`Let version ${version} of ${settings.name} give more`
		);
		if (done) await goto(`${here}#roles`);
	}
</script>

<Page
	title="{loaded.value?.settings.name ?? 'The program'} asks for more"
	text={({ version, waiting }) => (waiting ? (version ? `Version ${version} → ${waiting.version}` : `Version ${waiting.version}, its first`) : '')}
	{loaded}
	back={{ href: here, text: loaded.value?.settings.name ?? 'Program' }}
>
	{#snippet sign({ settings })}<Tile program={{ id, name: settings.name, icon: settings.icon }} size={64} />{/snippet}
	{#snippet children({ waiting, version, groups })}
		{#if waiting}
			<div class="two">
				<Section id="effect" title="If you accept" text="Waiting since {when(waiting.since)}. {version ? `Until then version ${version} counts, and the program runs.` : 'Until then no role counts.'}">
					<Effect {weighing} {groups} here={id} title="" />
					<div class="mt-5 flex flex-wrap gap-2">
						<Button disabled={loaded.busy || !weighing.ready} onclick={() => decide(true)}>Accept</Button>
						{#if waiting.putOff}
							<Button variant="outline" href={here}>Back</Button>
						{:else}
							<Button variant="outline" disabled={loaded.busy} onclick={() => decide(false)}>Not now</Button>
						{/if}
					</div>
				</Section>
				<div>
					{#if waiting.adds.length}
						<Section id="adds" title="New in it" text="What is in no role, nobody can do yet."><Actions actions={waiting.adds} /></Section>
					{/if}
					{#if waiting.drops.length}
						<Section id="drops" title="Gone from it" text="For older versions of the program it works for 90 more days."><Actions actions={waiting.drops} /></Section>
					{/if}
				</div>
			</div>
		{:else}
			<p class="quiet">Nothing waits here any more.</p>
		{/if}
	{/snippet}
</Page>
