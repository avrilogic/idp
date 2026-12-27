<script lang="ts">
	// The pass of the person, and three answers beside it: is it safe, where am
	// I signed in, what was the last thing.
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import LogIn from '@lucide/svelte/icons/log-in';
	import MonitorSmartphone from '@lucide/svelte/icons/monitor-smartphone';
	import ShieldAlert from '@lucide/svelte/icons/shield-exclamation-point';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import { browserName } from '#lib/account/browser.js';
	import { protection } from '#lib/account/protection.js';
	import { dayAndTime, onDay } from '#lib/format.js';
	import type { HeadProps } from '../way.js';
	import Pass from './Pass.svelte';
	import Seal from './Seal.svelte';

	let { me, photo, factors, sessions, visits, changePhoto }: HeadProps = $props();

	const p = $derived(factors && protection(factors));
	const others = $derived(sessions.filter((s) => !s.current).map((s) => browserName(s.browser)));
	const where = $derived(
		others.length > 2
			? `This one, ${others[0]} and ${others.length - 1} more`
			: new Intl.ListFormat('en').format(['This one', ...others]) + (others.length ? '' : ', nowhere else')
	);
	const last = $derived(visits[0]);
	const lastOn = $derived(sessions.find((s) => s.id === last?.sessionId));
</script>

{#snippet answer(Icon: typeof LogIn, kind: string, title: string, text: string, to: string)}
	<a class="answer" href={to}>
		<span class={kind}><Icon size={24} /></span>
		<span><b>{title}</b><small>{text}</small></span>
		<ChevronRight />
	</a>
{/snippet}

<div class="p-hero">
	<Pass
		name={me.name}
		email={me.email}
		confirmed
		{photo}
		{changePhoto}
		facts={[
			['Member since', onDay(me.createdAt)],
			['Opens with', p?.opens ?? '…']
		]}
	>
		{#snippet stub()}
			<Seal />
			<div><small>Status</small><span class="pass-big">{!p ? '…' : p.safe ? 'Protected' : 'One step only'}</span></div>
		{/snippet}
	</Pass>
	<nav class="answers" aria-label="At a glance">
		{#if p}
			{@render answer(p.safe ? ShieldCheck : ShieldAlert, p.safe ? 'good' : 'todo', p.safe ? 'You are well protected' : 'One step is missing', p.text, '#ways')}
			{@render answer(MonitorSmartphone, '', sessions.length === 1 ? 'Signed in on this browser' : `Signed in on ${sessions.length} browsers`, sessions.length === 1 ? 'And nowhere else' : where, '#browsers')}
			{#if last}
				{@render answer(LogIn, '', `Last signed in to ${last.programName}`, `${dayAndTime(timestampDate(last.signedInAt!))}, on ${lastOn?.current ? 'this browser' : browserName(lastOn?.browser ?? '')}`, '#log')}
			{:else}
				{@render answer(LogIn, '', 'No program yet', 'You will see here where your account was used last.', '#log')}
			{/if}
		{/if}
	</nav>
</div>
