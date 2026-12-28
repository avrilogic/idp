<script lang="ts">
	import '../app.css';
	import { Code, ConnectError } from '@connectrpc/connect';
	import { ModeWatcher } from 'mode-watcher';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import CircleUser from '@lucide/svelte/icons/circle-user';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import { Button, buttonVariants } from '#lib/components/ui/button/index.js';
	import { Toaster } from '#lib/components/ui/sonner/index.js';
	import ThemePicker from '#lib/components/ThemePicker.svelte';
	import Bell from '#lib/notifications/Bell.svelte';
	import Logo from '#lib/look/Logo.svelte';
	import ConfirmDialog from '#lib/account/ConfirmDialog.svelte';
	import ReportDialog from '#lib/report/ReportDialog.svelte';
	import { errorText, signIn } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';
	import { defaultTheme } from '#lib/themes.js';

	let { children } = $props();

	// Pages for people who come from a program or are not signed in: without a
	// session and without the app's frame.
	const outside = ['/signin', '/signout', '/denied', '/problem', '/join', '/move', '/recover', '/emergency', '/connect', '/upstream/callback'];
	const framed = $derived(!outside.includes(page.url.pathname));
	const wide = $derived(/^\/(account|admin|notifications)(\/|$)/.test(page.url.pathname));
	const width = $derived(wide ? 'wide' : 'mx-auto max-w-5xl px-4');
	let failed = $state('');
	let reporting = $state(false);

	async function load() {
		failed = '';
		try {
			await session.load();
		} catch (err) {
			// api.ts sends an unknown visitor to /signin; anything else is shown.
			if (ConnectError.from(err).code !== Code.Unauthenticated) failed = errorText(err);
		}
	}

	// Also after signing in, which does not load the page anew.
	$effect(() => {
		if (framed && !session.me) load();
	});

	async function signOut() {
		try {
			await signIn.signOut({});
		} finally {
			await goto('/signin');
			session.me = null;
		}
	}
</script>

<ModeWatcher {defaultTheme} disableHeadScriptInjection />
<!-- What they look like: "What has just been done" in looks/base.css. -->
<Toaster duration={5000} />

{#if !framed}
	{@render children()}
{:else if failed}
	<div class="grid min-h-screen place-content-center gap-4 p-8 text-center">
		<p class="text-muted-foreground">{failed}</p>
		<Button variant="outline" onclick={load}>Try again</Button>
	</div>
{:else if session.me}
	<header>
		<div class="{width} flex h-16 items-center gap-3 sm:gap-6">
			<a href="/"><Logo /></a>
			<div class="ml-auto flex items-center gap-1">
				<ThemePicker />
				<Bell />
				<DropdownMenu.Root>
					<DropdownMenu.Trigger class={buttonVariants({ variant: 'ghost', size: 'sm' })} aria-label="Account">
						<CircleUser class="sm:hidden" />
						<span class="hidden max-w-32 truncate sm:inline">{session.me.name}</span>
						<ChevronDown />
					</DropdownMenu.Trigger>
					<DropdownMenu.Content align="end" class="w-auto min-w-48">
						<div class="px-2 py-1.5 text-xs text-muted-foreground">{session.me.email}</div>
						<DropdownMenu.Separator />
						<DropdownMenu.Item onSelect={() => goto('/account')}>Account</DropdownMenu.Item>
						{#if session.me.admin}
							<DropdownMenu.Item onSelect={() => goto('/admin')}>Administration</DropdownMenu.Item>
						{/if}
						{#if session.me.mayReport}
							<DropdownMenu.Item onSelect={() => (reporting = true)}>Report a problem</DropdownMenu.Item>
						{/if}
						<DropdownMenu.Item onSelect={signOut}>Sign out</DropdownMenu.Item>
					</DropdownMenu.Content>
				</DropdownMenu.Root>
			</div>
		</div>
	</header>
	<main class={[width, !wide && 'py-6']}>
		{@render children()}
	</main>
	<ConfirmDialog />
	{#if session.me.mayReport}<ReportDialog bind:open={reporting} />{/if}
{/if}
