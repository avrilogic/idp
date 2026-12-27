<script lang="ts">
	// The page talks. The i at the right is the person; what idp does not know
	// yet is dashed.
	import DoorBody from '../DoorBody.svelte';
	import Host from '../Host.svelte';
	import Logo from '../Logo.svelte';
	import Route from '../Route.svelte';
	import type { DoorProps, Moment } from '../way.js';

	let { title, text, error, moment, goal = null, tenant, children }: DoorProps = $props();

	const titles: Record<Moment, string> = { signin: 'Hello again.', address: 'Nice to meet you.', code: 'Is it you?', name: 'And you are?' };
	const known = $derived({ head: !moment || moment === 'signin' || moment === 'name', body: moment !== 'address' });
</script>

{#snippet onward()}
	Sign in, then it goes on to {#if goal === null}your account{:else}<span class="marked">{goal?.name ?? 'the program'}</span>{/if}.
{/snippet}

<main class="w-door">
	<div class="figure" aria-hidden="true">
		<span class={['body', !known.body && 'open']}></span><span class={['head', !known.head && 'open']}></span>
	</div>
	<header class="w-bar"><Logo /><Host {tenant} /></header>
	<section class="w-ask">
		<DoorBody title={moment ? titles[moment] : title} text={moment === 'signin' && !text ? onward : text} {error}>
			{#if moment}<Route {moment} {goal} />{/if}
			{@render children()}
		</DoorBody>
	</section>
</main>
