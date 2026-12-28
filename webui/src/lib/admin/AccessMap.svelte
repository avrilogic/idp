<script lang="ts">
	// Who may use what, as a map to change it on; for narrow places, and for
	// more than a map can hold, as a list by program.
	import { program } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { Group } from '#lib/gen/idp/v1/people_pb.js';
	import type { Program } from '#lib/gen/idp/v1/program_pb.js';
	import type { ProgramRights } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import { accessPlan, type AccessLine } from './access.js';
	import AskWeighed, { type WeighedQuestion } from './AskWeighed.svelte';
	import { ALL, group } from './holder.js';
	import type { Loaded } from './loaded.svelte.js';
	import { groupNames } from './names.js';

	let { programs, groups, rights, loaded }: { programs: Program[]; groups: Group[]; rights: ProgramRights[]; /** The page, to be shown anew. */ loaded: Loaded<unknown> } = $props();

	const plan = $derived(accessPlan(programs, groups, rights));
	/** Programs that know roles: there a stop says as what, and leads to them. */
	const roles = $derived(new Set(rights.filter((r) => r.roles.length).map((r) => r.programId)));
	const color = (i: number) => `--line: var(--line-${(i % 5) + 1})`;
	const name = (p: Program) => p.settings?.name ?? p.id;
	const tile = (p: Program) => ({ id: p.id, name: name(p), icon: p.settings?.icon ?? '' });

	let question = $state<WeighedQuestion | null>(null);
	function change(line: AccessLine, p: Program, lets: boolean) {
		const { everybody, peopleIds, groupIds } = p.access!;
		const next = { everybody, peopleIds, groupIds: lets ? [...groupIds, line.id] : groupIds.filter((id) => id !== line.id) };
		const go = (seen: bigint) =>
			loaded.act(
				(how) => program.setAccess({ id: p.id, version: p.version, access: next, seen }, how),
				lets ? `${line.name} may use ${name(p)}` : `${line.name} may not use ${name(p)} any more`,
				`Change who may use ${name(p)}`
			);
		const told = lets ? 'The program is told who is in this group.' : 'The program is no longer told who is in this group.';
		question = {
			title: lets ? `Let “${line.name}” into ${name(p)}?` : `Keep “${line.name}” out of ${name(p)}?`,
			text: everybody
				? `Everybody may use it anyway. ${told}`
				: lets
					? `That is ${line.note} now, and whoever joins the group later. ${told}`
					: 'Whoever has no other way in is signed out there at once.',
			button: lets ? 'Let in' : 'Keep out',
			change: { case: 'setAccess', value: { id: p.id, access: next } },
			go
		};
	}
</script>

{#snippet stop(line: AccessLine, p: Program, here: boolean, as: string)}
	{#if roles.has(p.id)}
		{#if here}
			<a class="stop" href="/admin/programs/{p.id}#roles" title="{line.name}: {as || 'may use it'}" aria-label="{line.name} in {name(p)}: {as || 'may use it'}"></a>
			{#if as}<span class="as" aria-hidden="true">{as}</span>{/if}
		{:else if line.kind === 'group' || line.kind === 'everybody'}
			{@const to = line.kind === 'group' ? group(line.id) : ALL}
			<a class="stop open" href="/admin/programs/{p.id}/give?to={encodeURIComponent(to)}" title="Give a role" aria-label="{line.name} may not use {name(p)}: give a role"></a>
		{/if}
	{:else if line.kind === 'group'}
		<button
			type="button"
			class={['stop', !here && 'open']}
			disabled={loaded.busy}
			title={here ? 'Keep out' : 'Let in'}
			aria-label={here ? `${line.name} may use ${name(p)}: keep out` : `${line.name} may not use ${name(p)}: let in`}
			onclick={() => change(line, p, !here)}
		></button>
	{:else if here}
		<a class="stop" href="/admin/programs/{p.id}" title="Open {name(p)}" aria-label="{line.name}: may use {name(p)}"></a>
	{/if}
{/snippet}

{#snippet byProgram()}
	<ul class="access-list">
		{#each plan.stations as p, j (p.id)}
			{@const lines = plan.lines.map((l, i) => ({ ...l, i, role: l.as[j] })).filter((l) => l.stops[j])}
			<li>
				<Tile program={tile(p)} size={40} />
				<div>
					<a href="/admin/programs/{p.id}">{name(p)}</a>
					<p>
						{#each lines as l (l.i)}<span class="may" style={color(l.i)}>{l.name}{l.role && `: ${l.role}`}</span>{:else}Nobody may use it{/each}
					</p>
				</div>
			</li>
		{/each}
	</ul>
{/snippet}

<Section id="access" title="Who may use what">
	{#snippet acts()}
		<Button variant="ghost" size="sm" class="act" href="/admin/programs/new">Add a program</Button>
	{/snippet}
	{#if !programs.length}
		<p class="quiet">No programs yet. Add the first one: people then sign in to it with their account here.</p>
	{:else if !plan.fits}
		{@render byProgram()}
	{:else}
		<div class="access-box">
			<div class={['map access', roles.size && 'with-roles']} style="--stations: {plan.stations.length}">
				<div></div>
				{#each plan.stations as p (p.id)}
					<a class="station" href="/admin/programs/{p.id}"><Tile program={tile(p)} size={44} /><span>{name(p)}</span></a>
				{/each}
				{#each plan.lines as line, i (line.kind + line.id)}
					<div class="way-in" style={color(i)}>
						<b title={line.name}>{line.name}</b><small>{line.note}</small>
						{#if line.end >= 0}<span class="track"></span>{/if}
					</div>
					{#each plan.stations as p, j (p.id)}
						<div class="cell" class:last={i === plan.lines.length - 1} style={color(i)}>
							{#if j <= line.end}<span class="track" class:end={j === line.end}></span>{/if}
							{@render stop(line, p, line.stops[j]!, line.as[j]!)}
						</div>
					{/each}
				{/each}
			</div>
			{@render byProgram()}
			<p class="map-hint">
				<i></i>May use it.
				{#if groups.length}Press a stop of a group to change it, a free place to let it in.{:else}With a <a class="underline underline-offset-4" href="/admin/groups">group</a> you let several people in at once.{/if}
			</p>
		</div>
	{/if}
</Section>

<AskWeighed bind:question groups={groupNames(groups)} />
