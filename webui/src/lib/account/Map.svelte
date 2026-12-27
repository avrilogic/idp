<script lang="ts">
	// Where somebody is signed in, as a map: once across, once upright for
	// narrow places; the style sheet shows the one that fits.
	import { Button } from '#lib/components/ui/button/index.js';
	import { short } from '#lib/format.js';
	import type { Session } from '#lib/gen/idp/v1/me_pb.js';
	import Person from '#lib/look/Person.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import { browserName } from './browser.js';
	import BrowserIcon from './BrowserIcon.svelte';
	import { across, down, FAN, LINE, middle, yard } from './lanes.js';
	import type { Plan, Station } from './map.js';

	let {
		plan,
		photo,
		name,
		busy,
		endVisit,
		endSession
	}: {
		plan: Plan;
		photo: string;
		name: string;
		busy: boolean;
		endVisit: (s: Session, at: Station) => unknown;
		endSession: (s: Session) => unknown;
	} = $props();

	const n = $derived(plan.lines.length);
	const up = $derived(yard(n));
	const color = (i: number) => `--line: var(--line-${i + 1})`;
	const times = new Intl.ListFormat('en');
	const since = (j: number) => times.format(plan.stops.flatMap((line) => (line[j] ? [short(line[j].since)] : [])));
	const count = (many: number, what: string) => `${many} ${what}${many === 1 ? '' : 's'}`;
</script>

{#snippet label(s: Session)}
	<b title={s.browser}><BrowserIcon userAgent={s.browser} /><span>{browserName(s.browser)}</span></b>
	<small>{s.current ? 'This one, now' : `Last used ${short(new Date(Number(s.usedAt!.seconds) * 1000))}`}</small>
{/snippet}
{#snippet stop(i: number, j: number, style = '')}
	{@const [{ session }, at] = [plan.lines[i]!, plan.stations[j]!]}
	<button
		type="button"
		class="stop"
		{style}
		disabled={busy}
		title="Sign out here"
		aria-label="Sign out of {at.program.name} on {browserName(session.browser)}, signed in {short(plan.stops[i]![j]!.since)}"
		onclick={() => endVisit(session, at)}
	></button>
{/snippet}
{#snippet out(s: Session)}
	{#if !s.current}
		<Button variant="ghost" size="sm" class="act" disabled={busy} aria-label="Sign out {browserName(s.browser)}" onclick={() => endSession(s)}>Sign out</Button>
	{/if}
{/snippet}

<div class="map-box">
	<div class="map" style="--lines: {n}; --stations: {plan.stations.length}">
		<div></div>
		<div></div>
		{#each plan.stations as { program } (program.id)}
			<div class="station"><Tile {program} size={44} /><span>{program.name}</span></div>
		{/each}
		<div></div>
		<div class="fan">
			<svg class="lanes" width={FAN} height={LINE * n} viewBox="0 0 {FAN} {LINE * n}" aria-hidden="true">
				{#each plan.lines as { session }, i (session.id)}<path style={color(i)} d={across(i, n)} />{/each}
			</svg>
			<div style="position: absolute; top: {middle(n) - 26}px"><Person {photo} {name} size={52} /></div>
		</div>
		{#each plan.lines as { session, end }, i (session.id)}
			<div class="browser" style={color(i)}>
				{@render label(session)}
				<span class="track" class:end={end < 0}></span>
			</div>
			{#each plan.stations as { program }, j (program.id)}
				{@const here = plan.stops[i]![j]}
				<div class="cell" class:last={i === n - 1} style={color(i)}>
					{#if j <= end}<span class="track" class:end={j === end}></span>{/if}
					{#if here}
						{#if here.joined}<span class="join"></span>{/if}
						<span class="since" aria-hidden="true">{short(here.since)}</span>
						{@render stop(i, j)}
					{/if}
				</div>
			{/each}
			<div class="out">{@render out(session)}</div>
		{/each}
	</div>

	<div class="map-up" style="--yard: {up.width}px; --reach: {n > 3 ? '-8px -2px' : '-10px -8px'}">
		<ul>
			{#each plan.lines as { session }, i (session.id)}
				<li class="browser" style={color(i)}><div>{@render label(session)}</div>{@render out(session)}</li>
			{/each}
		</ul>
		<div class="fan" style="height: {up.height}px">
			<svg class="lanes" width={up.width} height={up.height} viewBox="0 0 {up.width} {up.height}" aria-hidden="true">
				{#each plan.lines as { session }, i (session.id)}<path style={color(i)} d={down(up.lanes[i]!, up.you, up.height)} />{/each}
			</svg>
			<div style="position: absolute; left: {up.you - 23}px; top: 3px"><Person {photo} {name} size={46} /></div>
			<p class="you" style="left: {up.you + 36}px">
				You<small>{count(n + plan.missing.lines, 'browser')}, {count(plan.stations.length + plan.missing.stations, 'program')}</small>
			</p>
		</div>
		<ul>
			{#each plan.stations as { program }, j (program.id)}
				<li class="row">
					<div>
						{#each plan.lines as { session, end }, i (session.id)}
							{@const x = up.lanes[i]!}
							{#if j <= end}<span class="track" class:end={j === end} style="{color(i)}; left: {x - 5}px"></span>{/if}
							{#if plan.stops[i]![j]?.joined}<span class="join" style="left: {x}px; width: {up.lanes[i + 1]! - x}px"></span>{/if}
							{#if plan.stops[i]![j]}{@render stop(i, j, `left: ${x - 5}px`)}{/if}
						{/each}
					</div>
					<Tile {program} size={40} />
					<div>{program.name}<small>{since(j)}</small></div>
				</li>
			{/each}
		</ul>
	</div>
</div>
