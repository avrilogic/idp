<script lang="ts">
	// The way: where somebody is, and where it goes.
	import Check from '@lucide/svelte/icons/check';
	import Goal from './Goal.svelte';
	import { goalName, here } from './here.js';
	import { wayOf, type Moment, type Program } from './way.js';

	let { moment, goal }: { moment: Moment; goal?: Program | null } = $props();
	const way = $derived(wayOf(moment, here()));
</script>

<ol class="way" aria-label="Your way">
	{#each way.stops as s, i (s.title)}
		<li class={i < way.at ? 'done' : i === way.at ? 'now' : 'next'} aria-current={i === way.at ? 'step' : undefined}>
			<span class="way-dot">{#if i < way.at}<Check size={14} strokeWidth={3} />{/if}</span>
			<span class="way-text">{s.title}{#if s.note}<small>{s.note}</small>{/if}</span>
		</li>
	{/each}
	<li class="goal"><Goal {goal} size={44} /><span class="way-text">{goalName(goal)}</span></li>
</ol>
