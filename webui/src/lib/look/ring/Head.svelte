<script lang="ts">
	// The ring: each part is one protection.
	import Check from '@lucide/svelte/icons/check';
	import Minus from '@lucide/svelte/icons/minus';
	import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
	import { protection } from '#lib/account/protection.js';
	import Person from '../Person.svelte';
	import { firstName, type HeadProps } from '../way.js';
	import Ring from './Ring.svelte';

	let { me, photo, factors }: HeadProps = $props();

	const p = $derived(factors && protection(factors));
	const first = $derived(firstName(me.name));
	const icons = { on: Check, low: TriangleAlert, off: Minus };
	const says = { on: '', low: ', weak', off: ', missing' };
</script>

<section class="r-hero">
	<Ring parts={p ? p.parts.map((part) => part.state) : ['off', 'off', 'off', 'off']} size={156} line={6}><Person {photo} name={me.name} size={122} /></Ring>
	<div>
		<h1>{!p ? `Hello, ${first}` : p.safe ? `You are safe, ${first}` : `One step is missing, ${first}`}</h1>
		<p>{p?.text}</p>
	</div>
	<ul>
		{#each p?.parts as { name, state } (name)}
			{@const Icon = icons[state]}
			<li class={state}><Icon strokeWidth={2.5} /><span>{name}<span class="sr-only">{says[state]}</span></span></li>
		{/each}
	</ul>
</section>
