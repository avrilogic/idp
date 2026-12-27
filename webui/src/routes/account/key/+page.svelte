<script lang="ts">
	// A new key, or what one may do.
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import { useSearchParams } from 'runed/kit';
	import * as v from 'valibot';
	import { goto } from '$app/navigation';
	import { fromLimits, programsOf, toLimits, untilOf, withLevel } from '#lib/account/keys.js';
	import Lasting from '#lib/account/Lasting.svelte';
	import MayIn from '#lib/account/MayIn.svelte';
	import NewKey from '#lib/account/NewKey.svelte';
	import { key as schema } from '#lib/account/schema.js';
	import Choices from '#lib/admin/Choices.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { agent } from '#lib/api.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import type { KeyProgram } from '#lib/gen/idp/v1/agent_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { onMount } from 'svelte';

	const params = useSearchParams(v.object({ id: v.optional(v.fallback(v.string(), ''), '') }), { pushHistory: false });

	const loaded = new Loaded(async () => {
		const { keys, programs } = await agent.listKeys({});
		const key = keys.find((k) => k.id === params.id);
		if (key) reset({ newState: { name: key.name, agent: key.agent, until: key.until ? 'same' : 'never', day: '', may: fromLimits(key.limits) } });
		// It keeps what it has in a program that its owner cannot use now.
		const away = (key?.limits ?? []).filter((l) => !programs.some((p) => p.id === l.programId));
		return { key, programs, away: away.map((l) => l.programId) };
	});
	onMount(() => void loaded.load());

	let made = $state('');
	const { form, errors, submitting, enhance, reset } = createForm(schema, { name: '', agent: true, until: '90', day: '', may: [] as string[] }, async (f) => {
		const key = loaded.value?.key;
		const its = { name: f.name, until: untilOf(f, key?.until), limits: toLimits(f.may) };
		if (key) {
			await loaded.save(() => agent.changeKey({ ...its, id: key.id, version: key.version }), 'Saved');
			await goto('/account#keys');
		} else {
			({ key: made } = await loaded.save(() => agent.makeKey({ ...its, agent: f.agent }), 'The key works'));
		}
	});

	const kinds = [
		['agent', 'An agent that decides by itself'],
		['script', 'A script that always does the same']
	] as const;
	function setKind(kind: string) {
		$form.agent = kind === 'agent';
		if ($form.agent && $form.until === 'never') $form.until = '90';
	}
	const title = $derived(params.id ? (loaded.value?.key?.name ?? 'Key') : 'Make a key');
	/** The ticked ones; a new one begins with looking only. */
	function setPrograms(ids: string[], programs: KeyProgram[]) {
		let may = $form.may;
		for (const { id } of programs) {
			const had = programsOf(may).includes(id);
			if (ids.includes(id) !== had) may = withLevel(may, id, had ? undefined : 'read');
		}
		$form.may = may;
	}
</script>

<svelte:head><title>{title} · Account</title></svelte:head>

<div class="account">
	<div class="page-head">
		<a href="/account#keys" class="page-back"><ArrowLeft size={16} />Account</a>
		<div class="page-title">
			<h1>{title}</h1>
			<p>With it a script or an agent works in your place, but never with more than you can do yourself. You can end it whenever you want.</p>
		</div>
	</div>
	{#if loaded.error}
		<p class="quiet">{loaded.error}</p>
	{:else if loaded.value && params.id && !loaded.value.key}
		<p class="quiet">This key is gone.</p>
	{:else if loaded.value}
		{@const { key, programs, away } = loaded.value}
		{@const chosen = programsOf($form.may)}
		<form class="two" method="POST" novalidate use:enhance>
			<Section id="what" title="What it is for">
				<div class="grid grid-cols-1 gap-6">
					<FormField label="Name" errors={$errors.name}>
						{#snippet children(attrs)}<Input type="text" name="key-name" placeholder="Claude on my laptop" bind:value={$form.name} {...attrs} />{/snippet}
					</FormField>
					{#if !key}
						<FormField label="Who uses it">
							{#snippet children(attrs)}<Choose class="w-full" options={kinds} disabled={$submitting} bind:value={() => ($form.agent ? 'agent' : 'script'), setKind} {...attrs} />{/snippet}
						</FormField>
					{/if}
					<Lasting bind:until={$form.until} bind:day={$form.day} agent={$form.agent} before={key?.until} errors={$errors.day} disabled={$submitting} />
				</div>
			</Section>
			<Section id="may" title="What it may do">
				<div class="grid grid-cols-1 gap-6">
					{#if !key?.app}
						<div class="grid gap-3">
							<h3 class="text-sm font-medium">In which programs</h3>
							<Choices label="Programs" all={programs} bind:chosen={() => chosen, (ids) => setPrograms(ids, programs)} disabled={$submitting} />
						</div>
					{/if}
					{#each programs.filter((p) => chosen.includes(p.id)) as p (p.id)}
						<MayIn program={p} bind:may={$form.may} disabled={$submitting} />
					{/each}
					{#each away.filter((id) => chosen.includes(id)) as id (id)}
						<div class="grid justify-items-start gap-2">
							<p class="quiet text-sm">It also has something in {id}. You cannot use that program with a key now, so the key does nothing there.</p>
							{#if !key?.app}<Button type="button" variant="outline" size="sm" onclick={() => ($form.may = withLevel($form.may, id))}>Take {id} away from it</Button>{/if}
						</div>
					{/each}
					{#if $errors.may?._errors?.length}<p class="text-sm text-destructive" role="alert">{$errors.may._errors[0]}</p>{/if}
					<Button class="justify-self-start" type="submit" disabled={$submitting}>{key ? 'Save' : 'Make the key'}</Button>
				</div>
			</Section>
		</form>
	{/if}
</div>

<NewKey key={made} name={$form.name} done={() => goto('/account#keys')} />
