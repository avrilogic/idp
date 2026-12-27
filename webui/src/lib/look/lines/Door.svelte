<script lang="ts">
	// Signing in is a ride from this browser through the card to the program;
	// opening an account is a trip whose steps lie below each other.
	import Check from '@lucide/svelte/icons/check';
	import DoorBody from '../DoorBody.svelte';
	import Goal from '../Goal.svelte';
	import { goalName, here } from '../here.js';
	import Host from '../Host.svelte';
	import Logo from '../Logo.svelte';
	import { wayOf, type DoorProps } from '../way.js';
	import Net from './Net.svelte';

	let { title, text, error, moment, goal = null, person, tenant, children }: DoorProps = $props();

	const way = $derived(moment && moment !== 'signin' ? wayOf(moment, '') : null);
	/** What the stops say, before and after. */
	const steps = $derived([
		{ done: person?.email || 'Address', small: 'Your address', next: 'Your address' },
		{ done: 'Confirmed', small: 'With the code from the mail', next: 'Code from the mail' },
		{ done: '', small: '', next: 'Name and password' }
	]);
</script>

{#snippet card()}<section class="l-card"><DoorBody {title} {text} {error} {children} /></section>{/snippet}

<main class="l-door">
	<Net />
	<header class="l-bar"><Logo /><Host {tenant} /></header>
	{#if way}
		<ol class="l-trip" aria-label="Your way">
			{#each way.stops as { title: stop }, i (stop)}
				<li class={['l-stop', i < way.at ? 'done' : i === way.at ? 'now' : 'next']} aria-current={i === way.at ? 'step' : undefined}>
					<span class="l-dot">{#if i < way.at}<Check strokeWidth={2.5} />{/if}</span>
					{#if i < way.at}<div>{steps[i]!.done}<small>{steps[i]!.small}</small></div>
					{:else if i === way.at}{@render card()}
					{:else}<div>{steps[i]!.next}</div>{/if}
				</li>
			{/each}
			<li class="l-stop next end"><span class="l-dot"></span><div><Goal {goal} size={40} />{goalName(goal)}</div></li>
		</ol>
	{:else if moment}
		<div class="l-ride">
			<div class="l-half from"><span>You<small>{here()}</small></span></div>
			{@render card()}
			<div class="l-half to"><span><Goal {goal} size={40} />{goalName(goal)}</span></div>
		</div>
	{:else}
		<div class="l-alone">{@render card()}</div>
	{/if}
</main>
