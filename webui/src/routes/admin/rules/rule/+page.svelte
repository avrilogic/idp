<script lang="ts">
	// One rule. The form is its sentence, with the choices in it (US8).
	import { useSearchParams } from 'runed/kit';
	import { toast } from 'svelte-sonner';
	import * as v from 'valibot';
	import { goto } from '$app/navigation';
	import { people, rights } from '#lib/api.js';
	import Choices from '#lib/admin/Choices.svelte';
	import { joined } from '#lib/admin/effect.js';
	import Effect from '#lib/admin/Effect.svelte';
	import { fromHolder, read } from '#lib/admin/holder.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { groupNames } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import PeoplePicker from '#lib/admin/PeoplePicker.svelte';
	import { emptyRule, fromRule, namesIn, reach, sentence, toRule } from '#lib/admin/rule.js';
	import { rule as schema, type RuleForm } from '#lib/admin/schema.js';
	import { Weighing } from '#lib/admin/weighing.svelte.js';
	import { create } from '@bufbuild/protobuf';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { createForm } from '#lib/form.js';
	import { RuleSchema } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';

	const params = useSearchParams(v.object({ rule: v.optional(v.fallback(v.string(), ''), '') }), { pushHistory: false });

	const loaded = new Loaded(async () => {
		const [all, { groups }, { programs }] = await Promise.all([rights.listRules({}), people.listGroups({}), rights.listRights({})]);
		const rule = all.rules.find((r) => r.rule!.id === params.rule)?.rule;
		const its = (rule?.these ?? []).map((h) => read(fromHolder(h))).filter((h) => h.kind === 'person');
		const found = await Promise.all(its.map(({ id }) => people.getPerson({ id }).catch(() => null)));
		const persons = found.flatMap((f) => f?.person ?? []);
		const actions = new Map(programs.map((p) => [p.programId, p.actions]));
		if (rule) {
			const newState = fromRule(rule, {
				group: (id) => groups.some((g) => g.id === id),
				person: (id) => persons.some((p) => p.id === id),
				program: (id) => all.programs.some((p) => p.programId === id),
				action: (id, name) => !!actions.get(id)?.some((a) => a.name === name)
			});
			reset({ newState });
		}
		const names = {
			...namesIn(all),
			groups: groupNames(groups),
			people: new Map(persons.map((p) => [p.id, p.name])),
			actions: new Map(programs.flatMap((p) => p.actions.map((a) => [`${p.programId} ${a.name}`, a.title])))
		};
		return { ...all, rule, names, groups, persons, actions, asked: all.programs.filter((p) => p.connected) };
	});

	const { form, errors, submitting, enhance, reset } = createForm(
		schema,
		emptyRule,
		async (f) => {
			const call = { rule: toRule(params.rule, f), seen: weighing.seen };
			await loaded.save((how) => rights.setRule(call, how), `The rule “${f.name}” holds`, `Save the rule “${f.name}”`);
			await goto('/admin/rules');
		},
		{
			failed(message) {
				toast.error(message);
				weighing.renew();
			}
		}
	);
	// Its name changes nothing, so it does not have to be asked about;
	// a new rule asks under one that no other has.
	const asked = $derived(JSON.stringify({ ...$form, name: 'x' }));
	const weighing = new Weighing(() => {
		const { success, output } = v.safeParse(schema, JSON.parse(asked));
		return loaded.value && success ? { case: 'setRule', value: { rule: { ...toRule(params.rule, output as RuleForm), name: loaded.value.rule?.name ?? crypto.randomUUID() } } } : null;
	});
	const draft = $derived(create(RuleSchema, toRule(params.rule, $form)));
	const where = $derived(reach(draft, loaded.value?.asked ?? []));

	const kinds = [
		['everybody', 'Everybody'],
		['these', 'These groups and people'],
		['keys', 'Keys, agents and programs']
	] as const;
	const levels = [
		['manage', 'Manage anything'],
		['change', 'Change or manage anything'],
		['read', 'Do anything at all'],
		['actions', 'Do certain things in one program']
	] as const;
	const places = [
		['all', 'All programs, also later ones'],
		['some', 'These programs']
	] as const;
	const factors = [
		['any', 'No matter how they signed in'],
		['second_factor', 'Signed in with a second factor'],
		['passkey', 'Signed in with a passkey']
	] as const;
</script>

{#snippet wrong(errors: string[] | undefined)}
	{#if errors?.length}<p class="text-sm text-destructive" role="alert">{errors[0]}</p>{/if}
{/snippet}

<Page title={params.rule ? (loaded.value?.rule?.name ?? 'Rule') : 'New rule'} {loaded} back={{ href: '/admin/rules', text: 'Rules' }}>
	{#snippet children({ rule, names, groups, networks, persons, actions, asked: programs })}
		{#if params.rule && !rule}
			<p class="quiet">This rule does not exist any more.</p>
		{:else}
			{@const its = actions.get($form.program) ?? []}
			<form class="two" method="POST" novalidate use:enhance>
				<div>
					<Section id="cannot" title="Who cannot do what">
						<div class="grid gap-6">
							<FormField label="Who">
								{#snippet children(attrs)}<Choose class="w-full" options={kinds} disabled={$submitting} bind:value={() => $form.who, (w) => ($form.who = w as RuleForm['who'])} {...attrs} />{/snippet}
							</FormField>
							{#if $form.who === 'these'}
								<div class="grid gap-3">
									{#if groups.length}<Choices label="Groups" all={groups} bind:chosen={$form.groups} disabled={$submitting} />{/if}
									<PeoplePicker bind:chosen={$form.people} known={persons} disabled={$submitting} />
									{@render wrong($errors.groups?._errors)}
								</div>
							{/if}
							<FormField label="Cannot">
								{#snippet children(attrs)}<Choose class="w-full" options={levels} disabled={$submitting} bind:value={() => $form.what, (w) => ($form.what = w as RuleForm['what'])} {...attrs} />{/snippet}
							</FormField>
							{#if $form.what === 'actions'}
								<FormField label="In which program" errors={$errors.program}>
									{#snippet children(attrs)}
										<Choose
											class="w-full"
											placeholder="Which program?"
											options={programs.map((p) => [p.programId, p.programName] as const)}
											disabled={$submitting}
											bind:value={
												() => $form.program,
												(id) => {
													$form.program = id;
													$form.actions = [];
												}
											}
											{...attrs}
										/>
									{/snippet}
								</FormField>
								{#if its.length}
									<div class="grid gap-3">
										<h3 class="text-sm font-medium">What</h3>
										<Choices label="What" all={its.filter((a) => !a.gone || $form.actions.includes(a.name)).map((a) => ({ id: a.name, name: a.title, note: a.help }))} bind:chosen={$form.actions} disabled={$submitting} />
										{@render wrong($errors.actions?._errors)}
									</div>
								{/if}
							{:else}
								<FormField label="Where">
									{#snippet children(attrs)}<Choose class="w-full" options={places} disabled={$submitting} bind:value={() => $form.where, (w) => ($form.where = w as RuleForm['where'])} {...attrs} />{/snippet}
								</FormField>
								{#if $form.where === 'some'}
									<div class="grid gap-3">
										<Choices label="Programs" all={programs.map((p) => ({ id: p.programId, name: p.programName }))} bind:chosen={$form.programs} disabled={$submitting} />
										{@render wrong($errors.programs?._errors)}
									</div>
								{/if}
							{/if}
						</div>
					</Section>
					<Section id="unless" title="Unless" text="One of these is enough. Without any, it holds always.">
						<div class="grid gap-6">
							<div class="grid gap-3">
								<h3 class="text-sm font-medium">They come from</h3>
								{#if networks.length}
									<Choices label="Networks" all={networks.map((n) => ({ id: n.id, name: n.name, note: n.ranges.join(', ') }))} bind:chosen={$form.networks} disabled={$submitting} />
								{:else}
									<p class="quiet">There is no network yet. You make one under <a href="/admin/rules#networks">Rules</a>.</p>
								{/if}
							</div>
							{#if $form.who === 'keys'}
								<p class="quiet">A key does not sign in, so for keys only networks count.</p>
							{:else}
								<FormField label="They are">
									{#snippet children(attrs)}<Choose class="w-full" options={factors} disabled={$submitting} bind:value={() => $form.with, (w) => ($form.with = w as RuleForm['with'])} {...attrs} />{/snippet}
								</FormField>
								<div class="flex items-center gap-3">
									<Switch id="lately" disabled={$submitting} bind:checked={$form.lately} />
									<Label for="lately" class="font-normal">Signed in within the last 15 minutes</Label>
								</div>
							{/if}
						</div>
					</Section>
				</div>
				<div>
					<Section id="sentence" title="The rule">
						<div class="grid gap-5">
							<p class="rule-sentence" role="status">{sentence(draft, names)}</p>
							<p class="quiet">{where.text}.{#if where.blind.length}{' '}In {joined(where.blind.map((p) => p.programName))} no network counts yet, so there it is as if everybody were elsewhere: say on its page that it knows where people are.{/if}</p>
							<FormField label="Name" errors={$errors.name}>
								{#snippet children(attrs)}<Input type="text" name="rule-name" placeholder="Managing from home" bind:value={$form.name} {...attrs} />{/snippet}
							</FormField>
						</div>
					</Section>
					<Section id="effect" title="What changes">
						{#if !weighing.asked}<p class="quiet">Finish the sentence. Then it stands here who can do what, before you save it.</p>{/if}
						<Effect {weighing} groups={names.groups} title="" />
						<Button class="mt-4" type="submit" disabled={$submitting || (weighing.asked && !weighing.ready)}>{$submitting ? 'Saving…' : 'Save the rule'}</Button>
					</Section>
				</div>
			</form>
		{/if}
	{/snippet}
</Page>
