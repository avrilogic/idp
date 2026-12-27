<script lang="ts">
	// A role out of chosen actions, made here and not by the program (US7).
	import { useSearchParams } from 'runed/kit';
	import { toast } from 'svelte-sonner';
	import * as v from 'valibot';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { people, program, rights } from '#lib/api.js';
	import Choices from '#lib/admin/Choices.svelte';
	import { cameSince, levels } from '#lib/admin/effect.js';
	import Effect from '#lib/admin/Effect.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { groupNames } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import { ownRole } from '#lib/admin/schema.js';
	import { Weighing } from '#lib/admin/weighing.svelte.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';

	const id = page.params.id!;
	const params = useSearchParams(v.object({ role: v.optional(v.fallback(v.string(), ''), '') }), { pushHistory: false });

	const loaded = new Loaded(async () => {
		const [found, { groups }, { programs }] = await Promise.all([program.getProgram({ id }), people.listGroups({}), rights.listRights({ programId: id })]);
		const all = programs[0]!;
		const role = all.roles.find((r) => r.own && r.id === params.role);
		if (role) reset({ newState: { name: role.title, actions: role.actions } });
		return { settings: found.program!.settings!, groups: groupNames(groups), rights: all, role, since: role ? cameSince(role, all).map((a) => a.name) : [] };
	});

	const { form, errors, submitting, enhance, reset } = createForm(
		ownRole,
		{ name: '', actions: [] as string[] },
		async ({ name, actions }) => {
			const call = { programId: id, role: loaded.value!.role?.id ?? '', name, actions, seen: weighing.seen };
			await loaded.save((how) => rights.setOwnRole(call, how), `The role “${name}” is saved`, `Save the role “${name}” in ${loaded.value!.settings.name}`);
			await goto(`/admin/programs/${id}#contents`);
		},
		{
			failed(message) {
				toast.error(message);
				weighing.renew();
			}
		}
	);
	const actions = $derived($form.actions);
	// A new one that nobody has yet changes nothing.
	const weighing = new Weighing(() => {
		const role = loaded.value?.role;
		return role && actions.length ? { case: 'setOwnRole', value: { programId: id, role: role.id, name: role.title, actions } } : null;
	});
</script>

<Page
	title={params.role ? (loaded.value?.role?.title ?? 'A role made here') : 'New role'}
	text={(v) => `In ${v.settings.name}`}
	{loaded}
	back={{ href: `/admin/programs/${id}`, text: loaded.value?.settings.name ?? 'Program' }}
>
	{#snippet sign({ settings })}<Tile program={{ id, name: settings.name, icon: settings.icon }} size={64} />{/snippet}
	{#snippet children({ rights, groups, role, since })}
		{#if params.role && !role}
			<p class="quiet">This role does not exist any more.</p>
		{:else}
			<Section id="role" title="What it contains" text="It never grows by itself. What the program brings later, you choose here.">
				<form class="grid max-w-3xl gap-6" method="POST" novalidate use:enhance>
					<FormField label="Name" errors={$errors.name} class="max-w-sm">
						{#snippet children(attrs)}<Input type="text" name="role-name" bind:value={$form.name} {...attrs} />{/snippet}
					</FormField>
					{#each levels as [level, name] (level)}
						{@const all = rights.actions.filter((a) => a.level === level && (!a.gone || $form.actions.includes(a.name)))}
						{#if all.length}
							<div class="grid gap-3">
								<h3 class="text-sm font-medium">{name}</h3>
								<Choices
									label={name}
									all={all.map((a) => ({ id: a.name, name: a.title, note: [since.includes(a.name) && 'New since you chose.', a.help].filter(Boolean).join(' ') }))}
									bind:chosen={$form.actions}
									disabled={$submitting}
								/>
							</div>
						{/if}
					{/each}
					{#if $errors.actions?._errors}<p class="text-sm text-destructive" role="alert">{$errors.actions._errors[0]}</p>{/if}
					<Effect {weighing} {groups} here={id} />
					<Button class="justify-self-start" type="submit" disabled={$submitting || (weighing.asked && !weighing.ready)}>Save the role</Button>
				</form>
			</Section>
		{/if}
	{/snippet}
</Page>
