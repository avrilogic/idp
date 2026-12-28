<script lang="ts">
	// What waits for an answer, and what has happened, day by day.
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import { goto } from '$app/navigation';
	import { Button } from '#lib/components/ui/button/index.js';
	import { dayAndTime, timeOf, when } from '#lib/format.js';
	import { NotificationKind as Kind, type Notification } from '#lib/gen/idp/v1/notification_pb.js';
	import { byDay, type Same } from './days.js';
	import { lookOf } from './kinds.js';
	import type { List } from './list.svelte.js';

	let {
		list,
		most = Infinity,
		left = () => {}
	}: {
		list: List;
		/** So many of what has happened. */
		most?: number;
		/** Somebody went to the page that one is about. */
		left?: () => void;
	} = $props();

	const days = $derived(byDay(list.entries.slice(0, most)));
	/** Those of which each one is shown. */
	let open = $state<string[]>([]);
	const shown = (same: Same): Same[] => (open.includes(same[0].id) ? same.map((e) => [e]) : [same]);

	function look(same: Same) {
		list.read(same);
		left();
	}
	function go(e: Notification) {
		look([e]);
		goto(e.target);
	}
</script>

{#snippet row(same: Same, waits = false)}
	{@const [e] = same}
	{@const { icon: Icon, urgent } = lookOf(e.kind)}
	{@const at = timestampDate(e.at!)}
	<li class={{ new: waits || !e.read, warn: urgent }}>
		<span class="row-icon"><Icon /></span>
		<div>
			<p>
				<a href={e.target} onclick={() => (waits ? left() : look(same))}>{e.title}</a>
				{#if same.length > 1}<button type="button" class="chip" aria-label="Show all {same.length}: {e.title}" onclick={() => open.push(e.id)}>{same.length} times</button>{/if}
			</p>
			<small>{e.text}</small>
			<small><time datetime={at.toISOString()} title={when(e.at)}>{waits ? dayAndTime(at) : timeOf(at)}</time></small>
			{#if waits}
				<div class="news-acts">
					<Button size="sm" onclick={() => (left(), goto(e.target))}>Look at it</Button>
					<Button size="sm" variant="outline" disabled={list.busy} onclick={() => list.refuse(e)}>Say no</Button>
				</div>
			{:else if e.kind === Kind.SIGN_IN && !e.read}
				<div class="news-acts">
					<Button size="sm" variant="outline" disabled={list.busy} onclick={() => list.read(same)}>That was me</Button>
					<Button size="sm" variant="outline" onclick={() => go(e)}>Not me</Button>
				</div>
			{/if}
		</div>
		{#if !waits && !e.read}<button type="button" class="news-dot" aria-label="Mark as read: {e.title}" title="Mark as read" disabled={list.busy} onclick={() => list.read(same)}></button>{/if}
	</li>
{/snippet}

{#if list.waiting.length}
	<section class="log news">
		<h3>Waits for you</h3>
		<ul>{#each list.waiting as w (w.id)}{@render row([w], true)}{/each}</ul>
	</section>
{/if}
{#each days as { day, all } (day)}
	<section class="log news">
		<h3>{day}</h3>
		<ul>{#each all.flatMap(shown) as same (same[0].id)}{@render row(same)}{/each}</ul>
	</section>
{/each}
