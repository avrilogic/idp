<script lang="ts">
	import AppWindow from '@lucide/svelte/icons/app-window';
	import DoorClosedLocked from '@lucide/svelte/icons/door-closed-locked';
	import Fence from '@lucide/svelte/icons/fence';
	import HeartPulse from '@lucide/svelte/icons/heart-pulse';
	import LayoutDashboard from '@lucide/svelte/icons/layout-dashboard';
	import ScrollText from '@lucide/svelte/icons/scroll-text';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import UserRound from '@lucide/svelte/icons/user-round';
	import UsersRound from '@lucide/svelte/icons/users-round';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import { errorText, factor } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';

	let { children } = $props();

	const parts = [
		{ name: 'Overview', href: '/admin', icon: LayoutDashboard },
		{ name: 'People', href: '/admin/people', icon: UserRound },
		{ name: 'Groups', href: '/admin/groups', icon: UsersRound },
		{ name: 'Programs', href: '/admin/programs', icon: AppWindow },
		{ name: 'Outposts', href: '/admin/outposts', icon: DoorClosedLocked },
		{ name: 'Rules', href: '/admin/rules', icon: Fence },
		{ name: 'Log', href: '/admin/log', icon: ScrollText },
		{ name: 'Settings', href: '/admin/settings', icon: SlidersHorizontal },
		{ name: 'Health', href: '/admin/health', icon: HeartPulse }
	];
	/** The backend refuses all of it without a second factor (US2.6); this says so before. */
	let isProtected = $state<boolean | null>(null);
	let error = $state('');
	onMount(async () => {
		try {
			const { factors } = await factor.getFactors({});
			isProtected = !!factors && (factors.passkeys.length > 0 || !!factors.appAddedAt);
		} catch (err) {
			error = errorText(err);
		}
	});
</script>

{#snippet notice(title: string, text: string)}
	<Card.Root class="my-6 max-w-xl">
		<Card.Header>
			<Card.Title><h1>{title}</h1></Card.Title>
			<Card.Description>{text}</Card.Description>
		</Card.Header>
		<Card.Content><Button href="/account" variant="outline">To your account</Button></Card.Content>
	</Card.Root>
{/snippet}

{#if !session.me?.admin}
	{@render notice('Not for this account', 'Only administrators can open this. Another administrator can give you the right.')}
{:else if isProtected === false}
	{@render notice(
		'First protect your account',
		'Whoever administers needs a passkey or an authenticator app. Add one under Account, then come back.'
	)}
{:else if isProtected}
	<div class="admin">
		<nav aria-label="Administration" class="admin-nav">
			{#each parts as { name, href, icon: Icon } (href)}
				{@const at = page.url.pathname === '/admin/connect' ? '/admin/programs' : page.url.pathname}
				{@const here = href === '/admin' ? at === href : at.startsWith(href)}
				<a {href} aria-current={here ? 'page' : undefined}><Icon size={19} />{name}</a>
			{/each}
		</nav>
		<div class="admin-page">
			{#key page.url.pathname}
				{@render children()}
			{/key}
		</div>
	</div>
{:else if error}
	<p class="py-6 text-sm text-muted-foreground">{error}</p>
{/if}
