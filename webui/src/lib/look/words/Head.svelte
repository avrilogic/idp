<script lang="ts">
	// The state of the account in whole sentences; what is marked leads there.
	import Camera from '@lucide/svelte/icons/camera';
	import { protection } from '#lib/account/protection.js';
	import Person from '../Person.svelte';
	import { firstName, type HeadProps } from '../way.js';

	let { me, photo, factors, sessions, visits, changePhoto }: HeadProps = $props();

	const p = $derived(factors && protection(factors));
	const first = $derived(firstName(me.name));
	const programs = $derived(new Set(visits.map((v) => v.programId)).size);

	const small = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'];
	const count = (n: number, what: string) => `${small[n] ?? n} ${what}${n === 1 ? '' : 's'}`;
</script>

{#snippet mark(text: string, to: string)}<a class="marked" href={to}>{text}</a>{/snippet}

<section class="w-hero">
	<div>
		<h1>{!p ? `Hello, ${first}.` : p.safe ? `You are safe, ${first}.` : `One step is missing, ${first}.`}</h1>
		{#if p}
			<p class="said">
				{#if p.safe}
					You sign in with {@render mark(p.opens, '#ways')}.
				{:else}
					Whoever has {factors?.passwordSetAt ? 'your password' : 'your linked account'} is in. {@render mark('A passkey or an app', '#ways')} changes that.
				{/if}
				Right now you are signed in on {@render mark(count(sessions.length, 'browser'), '#browsers')}, and {@render mark(count(programs, 'program'), '#browsers')}
				{programs === 1 ? 'uses' : 'use'} your account. They know you as {@render mark(me.email, '#me')}.
			</p>
		{/if}
	</div>
	<div class="figure">
		<span class="body"></span>
		<span class="head"><Person {photo} name={me.name} /></span>
		<button type="button" aria-label={photo ? 'Change your photo' : 'Choose a photo'} onclick={() => changePhoto()}><Camera /></button>
	</div>
</section>
