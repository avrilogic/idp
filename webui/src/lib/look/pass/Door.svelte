<script lang="ts">
	// The pass at the left, blank until somebody says who they are; the way is
	// printed on it.
	import DoorBody from '../DoorBody.svelte';
	import { goalName } from '../here.js';
	import Host from '../Host.svelte';
	import Logo from '../Logo.svelte';
	import Route from '../Route.svelte';
	import type { DoorProps, Moment } from '../way.js';
	import Pass from './Pass.svelte';
	import Rosette from './Rosette.svelte';
	import Seal from './Seal.svelte';

	let { title, text, error, moment, goal = null, person, tenant, children }: DoorProps = $props();

	const words: Record<Moment, string> = {
		signin: 'One account for all programs here. Your password stays with idp, the programs never see it.',
		address: 'This will be your pass. It fills in while you go.',
		code: 'Your address is on the pass. The code shows that it is yours.',
		name: 'Your address is confirmed. A little more, and the pass is yours.'
	};
</script>

<main class="p-door">
	<section class="p-side" aria-label="Your pass">
		<Rosette
			class="p-ground"
			curves={[
				[88, 9, 16, 7],
				[66, 16, 12, 9],
				[38, 20, 8, 10]
			]}
			line={0.28}
		/>
		<Logo size={28} />
		<div class="p-lift">
			<Pass name={person?.name?.trim()} email={person?.email} confirmed={person?.confirmed}>
				{#snippet stub()}
					{#if moment}<div><small>Goes on to</small><span class="pass-big">{goalName(goal)}</span></div>
					{:else}<Seal /><span class="pass-big">{tenant || 'idp'}</span>{/if}
				{/snippet}
				{#if moment}<Route {moment} {goal} />{/if}
			</Pass>
		</div>
		<p class="p-word">{words[moment ?? 'signin']}</p>
	</section>
	<section class="p-form">
		<DoorBody {title} {text} {error} {children} />
		<Host {tenant} />
	</section>
</main>
