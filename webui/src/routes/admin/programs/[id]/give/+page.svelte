<script lang="ts">
	// Gives a role. What it does stands below, and changes with every choice (US1).
	import { timestampFromDate } from '@bufbuild/protobuf/wkt';
	import { useSearchParams } from 'runed/kit';
	import { toast } from 'svelte-sonner';
	import * as v from 'valibot';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { people, program, rights } from '#lib/api.js';
	import Actions from '#lib/admin/Actions.svelte';
	import Effect from '#lib/admin/Effect.svelte';
	import { read, toHolder } from '#lib/admin/holder.js';
	import HolderPicker from '#lib/admin/HolderPicker.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { groupNames, namesOf } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import { endOf, giving, spans } from '#lib/admin/schema.js';
	import { Weighing } from '#lib/admin/weighing.svelte.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import { createForm } from '#lib/form.js';
	import { Proof } from '#lib/gen/idp/v1/program_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';

	const id = page.params.id!;
	const text = v.optional(v.fallback(v.string(), ''), '');
	const params = useSearchParams(v.object({ to: text, role: text }), { pushHistory: false, noScroll: true });

	const loaded = new Loaded(async () => {
		const [{ programs: every }, { groups }, { programs }, names] = await Promise.all([
			program.listPrograms({}),
			people.listGroups({}),
			rights.listRights({}),
			namesOf([read(params.to).kind === 'person' ? read(params.to).id : ''])
		]);
		const found = every.find((p) => p.id === id);
		if (!found) throw new Error('This program does not exist any more.');
		const its = programs.find((p) => p.programId === id)!;
		// Whoever takes no programs in would not know what to do with the role (US1.7).
		const others = its.takesPrograms ? every.filter((p) => p.id !== id) : [];
		const proves = new Set(programs.filter((p) => p.provesItself).map((p) => p.programId));
		return {
			settings: found.settings!,
			groups,
			known: [...names].map(([id, name]) => ({ id, name })),
			rights: its,
			others: others.map((p) => ({ id: p.id, name: p.settings?.name ?? p.id, icon: p.settings?.icon ?? '', not: proves.has(p.id) ? undefined : without(p.proof) })),
			alone: every.length === 1
		};
	});
	/** Why a program can have no role (US1.6). */
	const without = (proof: Proof) => (proof === Proof.SECRET ? 'Connects with a password. “Connect anew” on its page gives it a key of its own.' : 'Has no key of its own to prove itself with.');
	const name = () => loaded.value?.settings.name ?? 'the program';

	const { form, errors, submitting, enhance } = createForm(
		giving,
		{ to: params.to, role: params.role, until: 'never', day: '', why: '' },
		async (f) => {
			const role = loaded.value!.rights.roles.find((r) => r.id === f.role);
			await loaded.save((how) => rights.giveRole({ ...call(f)!, seen: weighing.seen }, how), `“${role?.title}” is given`, `Give the role “${role?.title}” in ${name()}`);
			await goto(`/admin/programs/${id}#roles`);
		},
		{
			failed(message) {
				toast.error(message);
				weighing.renew();
			}
		}
	);
	function call(f: { to: string; role: string; until: string; day: string; why: string }) {
		const holder = toHolder(f.to);
		if (!holder || !f.role) return null;
		const until = endOf(f);
		return { programId: id, role: f.role, holder, until: until && timestampFromDate(until), why: f.why.trim() };
	}
	// The reason changes nothing, so it does not have to be asked about.
	const chosen = $derived({ to: $form.to, role: $form.role, until: $form.until, day: $form.day });
	const asked = $derived(JSON.stringify(chosen));
	const weighing = new Weighing(() => {
		const value = call({ ...JSON.parse(asked), why: '' });
		return value && { case: 'giveRole', value };
	});
	$effect(() => {
		if (params.to !== $form.to) params.to = $form.to;
		if (params.role !== $form.role) params.role = $form.role;
	});
</script>

<Page title="Give a role" text={(v) => `In ${v.settings.name}`} {loaded} back={{ href: `/admin/programs/${id}`, text: loaded.value?.settings.name ?? 'Program' }}>
	{#snippet sign({ settings })}<Tile program={{ id, name: settings.name, icon: settings.icon }} size={64} />{/snippet}
	{#snippet children({ settings, rights, groups, known, others, alone })}
		{#if rights.roles.length}
			<form class="two giving" method="POST" novalidate use:enhance>
				<Section id="what" title="Who, and what">
					<div class="grid gap-6">
						<FormField label="Who" errors={$errors.to}>
							{#snippet children(attrs)}
								<HolderPicker bind:value={$form.to} {groups} programs={others} {known} disabled={$submitting} {...attrs} />
								{#if !rights.takesPrograms && !alone}
									<p class="text-xs text-muted-foreground">Other programs cannot be chosen: {settings.name} does not let any in yet.</p>
								{/if}
							{/snippet}
						</FormField>
						<FormField label="Role" errors={$errors.role}>
							{#snippet children({ id: field, ...attrs })}
								<RadioGroup.Root class="role-choice" aria-label="Role" disabled={$submitting} bind:value={$form.role} {...attrs}>
									{#each rights.roles as r, i (r.id)}
										<label for={i ? `${field}-${i}` : field}>
											<RadioGroup.Item id={i ? `${field}-${i}` : field} value={r.id} />
											<span>
												<b>{r.title}</b>
												<small>{r.everyone ? 'Everybody who may use the program has it.' : r.help || (r.own ? 'Made here' : '')}</small>
											</span>
										</label>
									{/each}
								</RadioGroup.Root>
							{/snippet}
						</FormField>
						<div class="grid gap-4 sm:grid-cols-2">
							<FormField label="Until">
								{#snippet children(attrs)}<Choose class="w-full" options={spans} disabled={$submitting} bind:value={() => $form.until, (v) => ($form.until = v as typeof $form.until)} {...attrs} />{/snippet}
							</FormField>
							{#if $form.until === 'date'}
								<FormField label="Last day" errors={$errors.day}>
									{#snippet children(attrs)}<Input type="date" name="last-day" bind:value={$form.day} {...attrs} />{/snippet}
								</FormField>
							{/if}
						</div>
						<FormField label="Why" errors={$errors.why}>
							{#snippet children(attrs)}<Input type="text" name="reason" placeholder="If you like. It stands beside the role and in the log." bind:value={$form.why} {...attrs} />{/snippet}
						</FormField>
					</div>
				</Section>
				<div>
					{#if rights.roles.find((r) => r.id === $form.role)}
						{@const chosen = rights.roles.find((r) => r.id === $form.role)!}
						<Section id="contains" title="“{chosen.title}” contains">
							<Actions actions={rights.actions.filter((a) => chosen.actions.includes(a.name))} />
						</Section>
					{/if}
					<Section id="effect" title="What changes">
						{#if !weighing.asked}<p class="quiet">Choose who, and a role. Then it stands here who can do what, before you give it.</p>{/if}
						<Effect {weighing} groups={groupNames(groups)} here={id} title="" />
						<Button class="mt-4" type="submit" disabled={$submitting || (weighing.asked && !weighing.ready)}>{$submitting ? 'Giving…' : 'Give the role'}</Button>
					</Section>
				</div>
			</form>
		{:else}
			<p class="quiet">This program has not said yet which roles it has.</p>
		{/if}
	{/snippet}
</Page>
