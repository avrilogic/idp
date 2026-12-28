<script lang="ts">
	// What a change does: who can do what from now on, or no more. It stands
	// below every form that changes rights (US1.4, US6).
	import ShieldUser from '@lucide/svelte/icons/shield-user';
	import { Level } from '#lib/gen/idp/v1/rights_pb.js';
	import { fromHere, kept, told, type InProgram, type Line } from './effect.js';
	import type { Weighing } from './weighing.svelte.js';

	let {
		weighing,
		groups,
		here = '',
		title = 'What changes'
	}: {
		weighing: Weighing;
		/** What groups are called, by id. */
		groups: Map<string, string>;
		/** The program whose page this is; it is not named again. */
		here?: string;
		/** Empty: there is one above it. */
		title?: string;
	} = $props();

	const programs = $derived(told(weighing.answer?.effect, here));
	const mine = $derived(fromHere(weighing.answer?.fromHere ?? []));
	const stays = $derived(kept(weighing.answer?.stays ?? [], groups));
	const signs: Record<Line['kind'], string> = { more: '+', less: '−', weaker: '!', same: '=' };
</script>

{#snippet line(l: Line)}
	<li class={l.kind}>
		<i aria-hidden="true">{signs[l.kind]}</i>
		<div>
			<p><b>{l.who}</b> {l.does}{l.actions.length ? ':' : '.'}</p>
			{#if l.actions.length}
				<div class="chips">
					{#each l.actions as a (a.name)}<span class="chip" class:strong={a.level === Level.MANAGE} title={a.help || a.name}>{a.title}</span>{/each}
				</div>
			{/if}
		</div>
	</li>
{/snippet}

{#snippet each(programs: InProgram[])}
	{#each programs as p (p.id)}
		{#if p.id !== here}<h4>{p.name}</h4>{/if}
		<ul>{#each p.lines as l, i (i)}{@render line(l)}{/each}</ul>
	{/each}
{/snippet}

{#if weighing.asked}
	<div class="effect" class:waits={!weighing.ready && !weighing.error} role="status" aria-label={title || 'What changes'}>
		{#if weighing.error}
			<p class="quiet">{weighing.error}</p>
		{:else if !weighing.answer}
			<p class="quiet">Looking what this changes…</p>
		{:else}
			{#if title}<h3>{title}</h3>{/if}
			{#if !programs.length}<p class="quiet">Nobody can do more or less by this.</p>{/if}
			{@render each(programs)}
			{#if stays.length}<ul>{#each stays as l, i (i)}{@render line(l)}{/each}</ul>{/if}
			{#if mine.length}
				<h3 class="for-you">For yourself, at this moment</h3>
				{@render each(mine)}
			{/if}
			{#if weighing.answer.confirm}
				<p class="touch"><ShieldUser size={18} aria-hidden="true" />Somebody gets more to manage, or in more cases, so you confirm this for itself.</p>
			{/if}
		{/if}
	</div>
{/if}
