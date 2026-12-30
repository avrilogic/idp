<script lang="ts">
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import Lightbulb from '@lucide/svelte/icons/lightbulb';
	import Mail from '@lucide/svelte/icons/mail';
	import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
	import Row from '#lib/account/Row.svelte';
	import Timeline from '#lib/account/Timeline.svelte';
	import { deletion, health, log, pairing, people, program, rights, settings } from '#lib/api.js';
	import { count } from '#lib/admin/access.js';
	import { endingSoon } from '#lib/admin/effect.js';
	import { fromHolder, read } from '#lib/admin/holder.js';
	import { groupNames, namesOf, programNames } from '#lib/admin/names.js';
	import AccessMap from '#lib/admin/AccessMap.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { SOON, stateOf } from '#lib/admin/state.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import Board from '#lib/look/Board.svelte';
	import Section from '#lib/look/Section.svelte';

	/** As many as stand beside the rest without making the page longer. */
	const LAST = 6;

	const loaded = new Loaded(async () => {
		const [known, found, { groups }, { invitations }, { programs }, { entries }, { settings: about, host }, { programs: its }, { askings }, { programs: open }] = await Promise.all([
			health.getHealth({}),
			people.listPeople({}),
			people.listGroups({}),
			people.listInvitations({}),
			program.listPrograms({}),
			log.listEntries({}),
			settings.getSettings({}),
			rights.listRights({}),
			pairing.listPairings({}),
			deletion.listOpenDeletions({})
		]);
		const ending = its.flatMap((r) => endingSoon(r.grants, SOON)).map((g) => read(fromHolder(g.holder)));
		const names = await namesOf(ending.map((h) => (h.kind === 'person' ? h.id : '')), found.people);
		const n = found.people.length;
		const figure = (n: number, one: string, many: string, href: string) => ({ n: String(n), what: n === 1 ? one : many, href });
		return {
			groups,
			programs,
			rights: its,
			invitations: invitations.length,
			entries: entries.slice(0, LAST),
			name: about!.name,
			host,
			figures: [
				found.more ? { n: `over ${n}`, what: 'people', href: '/admin/people' } : figure(n, 'person', 'people', '/admin/people'),
				figure(groups.length, 'group', 'groups', '/admin/groups'),
				figure(programs.length, 'program', 'programs', '/admin/programs')
			],
			state: stateOf(known, found.people, found.more, programs, { rights: its, names: new Map([...names, ...groupNames(groups), ...programNames(programs)]) }, askings, open)
		};
	});
</script>

<Page title="Overview" {loaded}>
	{#snippet top({ name, host, figures, state })}
		<Board {name} {host} {figures} good={state.good} title={state.title} text={state.text} watched={state.watched} />
	{/snippet}
	{#snippet children({ state, entries, invitations, programs, groups, rights })}
		<AccessMap {programs} {groups} {rights} {loaded} />
		<div class="two">
			<div>
				<Section id="todo" title="Worth a look">
					<ul class="rows">
						{#each state.todos as t (t.title + t.href)}
							<Row icon={t.urgent ? TriangleAlert : Lightbulb} tone={t.urgent ? 'todo' : undefined} title={t.title} text={t.text}>
								{#snippet acts()}<Button variant="ghost" size="sm" class="act" href={t.href} aria-label="Open: {t.title}">Open</Button>{/snippet}
							</Row>
						{/each}
						{#if invitations}
							<Row icon={Mail} title={count(invitations, 'open invitation', 'open invitations')} text="Nobody has opened an account with it yet">
								{#snippet acts()}<Button variant="ghost" size="sm" class="act" href="/admin/people#invitations" aria-label="Open the invitations">Open</Button>{/snippet}
							</Row>
						{/if}
						{#if !state.todos.length && !invitations}
							<Row icon={CircleCheck} tone="good" title="Nothing waits for you" text="No open invitations, nothing that needs a hand" />
						{/if}
					</ul>
				</Section>
			</div>
			<Timeline {entries} title="What happened last" all="/admin/log" />
		</div>
	{/snippet}
</Page>
