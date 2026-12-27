<script lang="ts">
	// Short, because the map below is what this look is about.
	import ShieldAlert from '@lucide/svelte/icons/shield-exclamation-point';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import { protection } from '#lib/account/protection.js';
	import Person from '../Person.svelte';
	import type { HeadProps } from '../way.js';

	let { me, photo, factors }: HeadProps = $props();
	const p = $derived(factors && protection(factors));
</script>

<div class="l-hero">
	<div>
		<Person {photo} name={me.name} size={56} />
		<div><h1>{me.name}</h1><p>{me.email}</p></div>
	</div>
	{#if p}
		<div class={['l-state', !p.safe && 'todo']}>
			{#if p.safe}<ShieldCheck size={26} />{:else}<ShieldAlert size={26} />{/if}
			<p><b>{p.safe ? 'Protected' : 'One step is missing'}</b>{p.text}</p>
		</div>
	{/if}
</div>
