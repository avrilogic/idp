<script lang="ts">
	// Entries of the log, day by day, with more on demand.
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import { Button } from '#lib/components/ui/button/index.js';
	import { dayOf, timeOf, when } from '#lib/format.js';
	import type { Entry } from '#lib/gen/idp/v1/log_pb.js';
	import { alarming, iconOf } from './icons.js';
	import { did, who, whom } from './words.js';

	let {
		entries,
		more,
		busy = false,
		me = '',
		names = new Map(),
		older
	}: {
		entries: Entry[];
		more: boolean;
		busy?: boolean;
		/** The account of whoever reads; they are "You". */
		me?: string;
		/** What groups are called, by id. */
		names?: Map<string, string>;
		/** Loads the ones before. */
		older: () => unknown;
	} = $props();

	const days = $derived.by(() => {
		const days: { day: string; all: Entry[] }[] = [];
		for (const e of entries) {
			const day = dayOf(timestampDate(e.at!));
			if (days.at(-1)?.day === day) days.at(-1)!.all.push(e);
			else days.push({ day, all: [e] });
		}
		return days;
	});

	/** Ids of groups become their names. Those of roles are for a restore only. */
	const read = (value: string) => value.replace(/^(?:grant|own_role|rule|network|agent):[0-9a-f-]{36};? /, '').replace(/(?:group|account|network):([0-9a-f-]{36})/g, (text, id) => names.get(id) ?? text);
	/** The program is named in the line already. */
	const shown = (e: Entry, value: string) => (e.programName && value.startsWith('client:') ? '' : read(value));
	function change(e: Entry): string {
		const [before, after] = [shown(e, e.before), shown(e, e.after)];
		return before ? `${before} → ${after || 'nothing'}` : after;
	}
</script>

{#if entries.length}
	{#each days as { day, all } (day)}
		<section class="log">
			<h3>{day}</h3>
			<ul>
				{#each all as e (e.number)}
					{@const Icon = iconOf(e.action)}
					<li class:warn={alarming.has(e.action)}>
						<span class="row-icon"><Icon /></span>
						<div>
							<p><b>{who(e, me)}</b> {did(e, me)} <b>{whom(e, me)}</b></p>
							{#if change(e)}<small>{change(e)}</small>{/if}
							{#if e.address}<small>from {e.address}</small>{/if}
						</div>
						<time datetime={timestampDate(e.at!).toISOString()} title={when(e.at)}>{timeOf(timestampDate(e.at!))}</time>
					</li>
				{/each}
			</ul>
		</section>
	{/each}
	{#if more}
		<Button class="mt-3" variant="outline" size="sm" disabled={busy} onclick={older}>Show older ones</Button>
	{/if}
{:else}
	<p class="quiet py-6">Nothing here.</p>
{/if}
