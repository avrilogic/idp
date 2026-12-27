<script lang="ts">
	// One card. The way leads from the ring, which closes step by step, to the
	// program.
	import Mail from '@lucide/svelte/icons/mail';
	import DoorBody from '../DoorBody.svelte';
	import Goal from '../Goal.svelte';
	import { goalName, here } from '../here.js';
	import Host from '../Host.svelte';
	import Logo from '../Logo.svelte';
	import Person from '../Person.svelte';
	import { wayOf, type DoorProps } from '../way.js';
	import Mark from './Mark.svelte';
	import Ring from './Ring.svelte';

	let { title, text, error, moment, goal = null, person, tenant, children }: DoorProps = $props();

	/** Signing in, the ring is there; opening an account, a part for each step. */
	const parts = $derived.by(() => {
		if (!moment || moment === 'signin') return Array.from({ length: 4 }, () => 'on' as const);
		const { stops, at } = wayOf(moment, '');
		return stops.map((_, i) => (i < at ? ('on' as const) : ('off' as const)));
	});
</script>

{#snippet ring()}
	<Ring {parts} size={72} line={7}>
		{#if moment === 'code'}<span class="person" style="--size: 50px"><Mail strokeWidth={1.75} /></span>{:else}<Person name={person?.name?.trim()} size={50} />{/if}
	</Ring>
{/snippet}

<main class="r-door">
	<Logo />
	<section class="r-card">
		{#if moment}
			<div class="r-way" role="img" aria-label="Your way: you on {here()}, idp, {goalName(goal)}">
				{@render ring()}
				<span class={['line', moment === 'signin' && 'on']}></span>
				<span class="middle"><Mark size={24} /></span>
				<span class="line"></span>
				<Goal {goal} size={60} />
				<small>You</small><small>idp</small><small>{goalName(goal)}</small>
			</div>
		{:else}
			<div class="r-alone">{@render ring()}</div>
		{/if}
		<DoorBody {title} {text} {error} {children} />
	</section>
	<Host {tenant} />
</main>
