<script lang="ts">
	// What a key may do in one program: a level, and single things beside it.
	import Choices from '#lib/admin/Choices.svelte';
	import { joined } from '#lib/admin/effect.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { KeyProgram } from '#lib/gen/idp/v1/agent_pb.js';
	import { actionsOf, levelOf, levels, split, withActions, withLevel } from './keys.js';

	let {
		program,
		label = `What it may do in ${program.name}`,
		may = $bindable(),
		disabled = false
	}: { program: KeyProgram; label?: string; /** Of all programs, as keys.ts writes it. */ may: string[]; disabled?: boolean } = $props();

	const level = $derived(levelOf(may, program.id));
	const chosen = $derived(actionsOf(may, program.id));
	const parts = $derived(split(program.actions, level));
	const now = $derived(parts.covered.filter((a) => a.mine).map((a) => a.title));
	/** Nobody can give what they do not have; what the key has already stays to be seen. */
	const beside = $derived(parts.beside.filter((a) => a.mine || chosen.includes(a.name)));
	let opened = $state(false);
	const open = $derived(level === 'some' || opened || chosen.length > 0);

	function setLevel(to: string) {
		const next = withLevel(may, program.id, to);
		const { beside } = split(program.actions, levelOf(next, program.id));
		may = withActions(next, program.id, chosen.filter((name) => !program.actions.some((a) => a.name === name) || beside.some((a) => a.name === name)));
	}
</script>

<div class="grid grid-cols-1 gap-3">
	<FormField {label}>
		{#snippet children(attrs)}<Choose class="w-full" options={levels} {disabled} bind:value={() => level ?? '', setLevel} {...attrs} />{/snippet}
	</FormField>
	{#if level !== 'some'}
		<p class="quiet text-sm">
			{now.length ? `That is: ${joined(now)}.` : 'You can do nothing of that there yourself, so for now it cannot either.'}
		</p>
	{/if}
	{#if open && beside.length}
		{#if level !== 'some'}<h3 class="text-sm font-medium">And beside that</h3>{/if}
		<Choices
			label="Single things in {program.name}"
			all={beside.map((a) => ({ id: a.name, name: a.title, note: a.mine ? undefined : 'You cannot do this any more, so it cannot either' }))}
			bind:chosen={() => chosen, (names) => (may = withActions(may, program.id, names))}
			{disabled}
		/>
	{:else if beside.length}
		<Button type="button" variant="link" size="sm" class="h-auto min-h-6 justify-self-start p-0" {disabled} onclick={() => (opened = true)}>Allow single things beside that</Button>
	{/if}
</div>
