<script lang="ts">
	import CheckCheck from '@lucide/svelte/icons/check-check';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import { useSearchParams } from 'runed/kit';
	import { onMount } from 'svelte';
	import * as v from 'valibot';
	import { Button } from '#lib/components/ui/button/index.js';
	import Entries from '#lib/notifications/Entries.svelte';
	import { bell, List } from '#lib/notifications/list.svelte.js';
	import Nothing from '#lib/notifications/Nothing.svelte';
	import { session } from '#lib/session.svelte.js';

	const params = useSearchParams(v.object({ show: v.optional(v.fallback(v.picklist(['', 'new', 'account', 'admin']), ''), '') }), {
		pushHistory: false,
		noScroll: true
	});
	const list = new List();
	const parts = $derived([
		{ id: '', name: 'All', filter: {} },
		{ id: 'new', name: bell.count ? `New, ${bell.count}` : 'New', filter: { onlyNew: true } },
		...(session.me?.admin
			? ([
					{ id: 'account', name: 'Your account', filter: { administration: false } },
					{ id: 'admin', name: 'Administration', filter: { administration: true } }
				] as const)
			: [])
	] as const);

	const load = () => list.load(parts.find((p) => p.id === params.show)?.filter);
	onMount(load);
	function show(id: typeof params.show) {
		params.show = id;
		load();
	}
	const fresh = $derived(list.entries.some((e) => !e.read) || bell.count > list.waiting.length);
</script>

<svelte:head><title>Notifications · idp</title></svelte:head>

<div class="account news-page">
	<div class="page-head">
		<div class="page-title"><h1>Notifications</h1></div>
		<div class="page-acts">
			{#if fresh}<Button variant="ghost" class="act" disabled={list.busy} onclick={list.readAll}><CheckCheck />Mark all as read</Button>{/if}
			<Button variant="ghost" class="act" href="/account/notifications"><SlidersHorizontal />What comes, and how</Button>
		</div>
		<div class="pills basis-full" role="group" aria-label="What to show">
			{#each parts as p (p.id)}
				<button type="button" aria-pressed={params.show === p.id} onclick={() => show(p.id)}>{p.name}</button>
			{/each}
		</div>
	</div>
	{#if list.there}
		<div class="news-list">
			{#if list.entries.length || list.waiting.length}
				<Entries {list} />
			{:else if params.show === 'new'}
				<Nothing title="Nothing new" text="You have seen everything." />
			{:else}
				<Nothing title="Nothing here yet" />
			{/if}
		</div>
		<div class="account-end">
			<span>Kept for 90 days. <a href="/account/log" class="underline underline-offset-4">The log of your account</a> goes further back.</span>
			{#if list.more}<Button variant="outline" size="sm" disabled={list.busy} onclick={list.older}>Show older ones</Button>{/if}
		</div>
	{/if}
</div>
