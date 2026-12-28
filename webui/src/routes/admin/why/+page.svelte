<script lang="ts">
	// Why somebody can, or cannot, do something in a program (US3). The answer
	// comes from the code that answers in the program.
	import { useSearchParams } from 'runed/kit';
	import * as v from 'valibot';
	import { people, program, rights } from '#lib/api.js';
	import { person, program as programOf, read } from '#lib/admin/holder.js';
	import HolderPicker from '#lib/admin/HolderPicker.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { groupNames, namesOf } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import { fact, had, wouldWork } from '#lib/admin/why.js';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { errorText } from '#lib/api.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Fact_Step, Needed, type WhyNotResponse } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';

	const text = v.optional(v.fallback(v.string(), ''), '');
	const no = v.optional(v.fallback(v.boolean(), false), false);
	const params = useSearchParams(v.object({ person: text, /** A program that asks for itself, in place of a person. */ asking: text, program: text, action: text, key: no, from: text, with: text, lately: no }), {
		pushHistory: false,
		noScroll: true
	});

	const loaded = new Loaded(async () => {
		const [{ programs }, { groups }, all, { rules, networks, programs: obey }, names] = await Promise.all([
			program.listPrograms({}),
			people.listGroups({}),
			rights.listRights({}),
			rights.listRules({}),
			namesOf([params.person])
		]);
		const known = new Map(all.programs.map((p) => [p.programId, p]));
		// Only where something is known of what can be done.
		const asked = programs.filter((p) => known.get(p.id)?.version);
		const able = programs.filter((p) => known.get(p.id)?.provesItself).map((p) => ({ id: p.id, name: p.settings?.name ?? p.id, icon: p.settings?.icon ?? '' }));
		return { programs: asked.map((p) => [p.id, p.settings?.name ?? p.id] as const), able, rights: known, groups: groupNames(groups), names, blind: obey.flatMap((p) => (p.knowsWhere ? [] : p.programId)), networks: new Map(networks.map((n) => [n.id, n.name])), rules: new Map(rules.map((r) => [r.rule!.id, r.rule!.name])) };
	});
	const actions = $derived(loaded.value?.rights.get(params.program)?.actions ?? []);

	let answer = $state.raw<WhyNotResponse | null>(null);
	let names = $state.raw(new Map<string, string>());
	let error = $state('');
	$effect(() => {
		const [accountId, askingProgramId, programId, action] = [params.asking ? '' : params.person, params.asking, params.program, params.action];
		const byKey = params.key && !askingProgramId;
		const networkId = loaded.value?.networks.has(params.from) ? params.from : '';
		const as = byKey || askingProgramId ? {} : { with: strengths[params.with], lately: params.lately };
		if (!(accountId || askingProgramId) || !programId || !actions.some((a) => a.name === action)) {
			answer = null;
			return;
		}
		let late = false;
		error = '';
		(async () => {
			try {
				const said = await confirm.around(() => rights.whyNot({ accountId, askingProgramId, programId, action, byKey, networkId, ...as }));
				const known = await namesOf([accountId, ...said.had.map((h) => h.takenBy)], [...loaded.value!.names].map(([id, name]) => ({ id, name })));
				if (!late) [answer, names] = [said, known];
			} catch (err) {
				if (!late) [answer, error] = [null, errorText(err)];
			}
		})();
		return () => void (late = true);
	});
	const about = $derived({
		person: params.asking ? (loaded.value?.able.find((p) => p.id === params.asking)?.name ?? params.asking) : (names.get(params.person) ?? 'This person'),
		itself: !!params.asking,
		program: loaded.value?.programs.find(([id]) => id === params.program)?.[1] ?? 'the program',
		groups: loaded.value?.groups ?? new Map<string, string>(),
		people: names,
		rules: loaded.value?.rules,
		networks: loaded.value?.networks,
		blind: loaded.value?.blind.includes(params.program)
	});
	const strengths: Record<string, Needed> = { second_factor: Needed.SECOND_FACTOR, passkey: Needed.PASSKEY };
	const factors = [
		['password', 'With a password'],
		['second_factor', 'With a second factor'],
		['passkey', 'With a passkey']
	] as const;
	const works = $derived(answer && loaded.value ? wouldWork(answer, loaded.value.networks, about.blind) : '');
	const title = $derived(actions.find((a) => a.name === params.action)?.title ?? '');
	/** Everybody who has one of these roles would do; here it is about giving one. */
	const who = $derived(params.asking ? programOf(params.asking) : params.person ? person(params.person) : '');
	const give = (role: string) => `/admin/programs/${params.program}/give?to=${encodeURIComponent(who)}&role=${encodeURIComponent(role)}`;
	function ask(text: string) {
		const { kind, id } = read(text);
		[params.person, params.asking] = kind === 'program' ? ['', id] : [id, ''];
	}
	const holders = (role: string) =>
		(loaded.value?.rights.get(params.program)?.grants ?? []).flatMap((g) => {
			if (g.role !== role) return [];
			return g.holder?.who.case === 'groupId' ? (about.groups.get(g.holder.who.value) ?? []) : g.holder?.who.case === 'everybody' ? 'Everybody' : [];
		});
</script>

<Page title="Why not?" text="What somebody can do in a program, step by step, as the program decides it." {loaded} back={{ href: '/admin/people', text: 'People' }}>
	{#snippet children({ programs, able, names: known, networks })}
		<div class="two">
			<Section id="question" title="The question">
				{#if programs.length}
					<div class="grid max-w-md gap-5">
						<FormField label="Who">
							{#snippet children(attrs)}
								<HolderPicker
									single
									programs={able}
									known={[...known, ...names].map(([id, name]) => ({ id, name }))}
									bind:value={() => who, ask}
									{...attrs}
								/>
							{/snippet}
						</FormField>
						<FormField label="In which program">
							{#snippet children(attrs)}
								<Choose
									class="w-full"
									placeholder="Which program?"
									options={programs}
									bind:value={
										() => params.program,
										(v) => {
											params.program = v;
											params.action = '';
										}
									}
									{...attrs}
								/>
							{/snippet}
						</FormField>
						<FormField label="What">
							{#snippet children(attrs)}
								<Choose class="w-full" placeholder="What do they want to do?" disabled={!actions.length} options={actions.map((a) => [a.name, a.title] as const)} bind:value={() => params.action, (v) => (params.action = v)} {...attrs} />
							{/snippet}
						</FormField>
						{#if !params.asking}
							<div class="flex items-center gap-3">
								<Switch id="by-key" bind:checked={() => params.key, (on) => (params.key = on)} />
								<Label for="by-key" class="font-normal">With a key of theirs, or by an agent</Label>
							</div>
						{/if}
						{#if networks.size}
							<FormField label="From where">
								{#snippet children(attrs)}<Choose class="w-full" options={[['elsewhere', 'Somewhere else'], ...networks]} bind:value={() => (networks.has(params.from) ? params.from : 'elsewhere'), (v) => (params.from = v)} {...attrs} />{/snippet}
							</FormField>
						{/if}
						{#if !params.key && !params.asking}
							<FormField label="Signed in">
								{#snippet children(attrs)}<Choose class="w-full" options={factors} bind:value={() => (strengths[params.with] ? params.with : 'password'), (v) => (params.with = v)} {...attrs} />{/snippet}
							</FormField>
							<div class="flex items-center gap-3">
								<Switch id="lately" bind:checked={() => params.lately, (on) => (params.lately = on)} />
								<Label for="lately" class="font-normal">Within the last 15 minutes</Label>
							</div>
						{/if}
					</div>
				{:else}
					<p class="quiet">No program has said yet what can be done in it.</p>
				{/if}
			</Section>
			<Section id="answer" title="The answer">
				{#if error}
					<p class="quiet">{error}</p>
				{:else if !answer}
					<p class="quiet">Choose somebody, a program and what they want to do there.</p>
				{:else}
					<div class="effect" role="status">
						<ul>
							{#each answer.facts as f, i (i)}
								{@const { text, note } = fact(f, about)}
								<li class={f.ok ? 'fits' : 'less'}><i aria-hidden="true">{f.ok ? '✓' : '✗'}</i><div><p><span class="sr-only">{f.ok ? 'Yes: ' : 'No: '}</span>{text}</p>{#if note}<small>{note}</small>{/if}</div></li>
							{/each}
						</ul>
						<p class="verdict-line"><b>{answer.yes ? 'Yes.' : 'No.'}</b> {about.person} {answer.yes ? 'can' : 'cannot'} do “{title}” in {about.program}{works ? ' like this' : ''}.{#if works}{' '}{works}{/if}</p>
						{#each answer.had as h, i (i)}<p class="quiet">Until lately {params.asking ? 'it' : 'they'} had {had(h, about)}.</p>{/each}
					</div>
					{#if !answer.yes && answer.roles.length && !answer.facts.some((f) => (f.step === Fact_Step.HAS && f.ok) || (f.step === Fact_Step.IN_PERSON && !f.ok))}
						<h3 class="mt-6 text-sm font-medium">Roles that contain it</h3>
						<ul class="rows">
							{#each answer.roles as r (r.id)}
								{@const has = holders(r.id)}
								<li class="plain">
									<div><b>{r.title}</b><small>{has.length ? `${has.join(', ')} ${has.length === 1 ? 'has' : 'have'} it` : r.everyone ? 'Everybody who may use the program has it' : r.help}</small></div>
									<div class="row-acts"><Button variant="ghost" size="sm" class="act" href={give(r.id)} aria-label="Give “{r.title}”">Give it</Button></div>
								</li>
							{/each}
						</ul>
					{/if}
				{/if}
			</Section>
		</div>
	{/snippet}
</Page>
