<script lang="ts">
	// The bell in the header: how much is new, and the newest of it. On a phone
	// it leads to the page with everything.
	import BellIcon from '@lucide/svelte/icons/bell';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import { onMount } from 'svelte';
	import { afterNavigate } from '$app/navigation';
	import { Button, buttonVariants } from '#lib/components/ui/button/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import Entries from './Entries.svelte';
	import { bell, List } from './list.svelte.js';
	import Nothing from './Nothing.svelte';

	const list = new List();
	let open = $state(false);
	/** Whether there was something new when it was opened. */
	let some = $state(false);
	const label = $derived(bell.count ? `Notifications, ${bell.count} new` : 'Notifications');

	async function opened(is: boolean) {
		if (!is) return;
		list.there = false;
		await list.load();
		some = bell.count > 0;
	}

	afterNavigate(() => void bell.look());
	onMount(() => {
		const look = () => void bell.look();
		look();
		const minute = setInterval(look, 60_000);
		return () => clearInterval(minute);
	});
</script>

<!-- Whoever comes back to the window wants to know what is new now. -->
<svelte:document onvisibilitychange={() => void bell.look()} />

{#snippet sign()}
	<BellIcon />
	{#if bell.count}<span class="bell-count" aria-hidden="true">{bell.count > 99 ? '99+' : bell.count}</span>{/if}
{/snippet}

<Button variant="ghost" size="icon" class="relative sm:hidden" href="/notifications" aria-label={label}>{@render sign()}</Button>
<Popover.Root bind:open onOpenChange={opened}>
	<Popover.Trigger class={[buttonVariants({ variant: 'ghost', size: 'icon' }), 'relative hidden sm:inline-flex']} aria-label={label}>{@render sign()}</Popover.Trigger>
	<Popover.Content align="end" class="w-[440px] gap-0 rounded-2xl p-0" aria-label="Notifications">
		<header class="news-head flex min-h-14 items-center gap-1 pr-2 pl-5">
			<h2 class="mr-auto text-[19px] font-semibold">Notifications</h2>
			{#if list.entries.some((e) => !e.read)}
				<Button variant="ghost" size="sm" class="act" disabled={list.busy} onclick={list.readAll}>Mark all as read</Button>
			{/if}
			<Button variant="ghost" size="icon" href="/account/notifications" aria-label="Choose what comes, and how" title="What comes, and how" onclick={() => (open = false)}>
				<SlidersHorizontal />
			</Button>
		</header>
		{#if list.there && some}
			<div class="max-h-[66vh] overflow-y-auto px-5 pb-3"><Entries {list} most={8} left={() => (open = false)} /></div>
		{:else if list.there}
			<Nothing />
		{:else}
			<div class="h-40"></div>
		{/if}
		<a href="/notifications" class="news-all" onclick={() => (open = false)}>{some || !list.there ? 'Show all' : 'Show what you have read'}</a>
	</Popover.Content>
</Popover.Root>
