<script lang="ts">
	// What somebody, a group, or another program can do in every program, and by
	// what (US2.1, US2.2; specs/016-service-identity, US1.3).
	import { Button } from '#lib/components/ui/button/index.js';
	import type { HolderRights } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import { byWhat, joined, letIn, untilText, usedText } from './effect.js';

	let {
		title,
		text,
		programs,
		icons,
		groups,
		person = '',
		itself = '',
		rules = new Map()
	}: {
		title: string;
		text?: string;
		programs: HolderRights[];
		/** The signs of the programs, by id. */
		icons: Map<string, string>;
		groups: Map<string, string>;
		/** The account whose it is. */
		person?: string;
		/** The program whose it is. */
		itself?: string;
		/** What rules are called, by id. */
		rules?: Map<string, string>;
	} = $props();
	/** On the page of a group, what was given to it needs no words; and a program has nothing else. */
	const by = (way: string) => (person ? way : itself ? '' : way.startsWith('through ') ? 'given to this group' : way);
</script>

<Section id="may" {title} {text}>
	{#snippet acts()}
		{#if person || itself}<Button variant="ghost" size="sm" class="act" href="/admin/why?{person ? `person=${person}` : `asking=${itself}`}">Why not?</Button>{/if}
	{/snippet}
	{#if programs.length}
		<ul class="rows">
			{#each programs as p (p.programId)}
				<li class="with-face goes">
					<Tile program={{ id: p.programId, name: p.programName, icon: icons.get(p.programId) ?? '' }} size={42} />
					<div>
						<b><a href="/admin/programs/{p.programId}">{p.programName}</a></b>
						{#each p.roles as r, i (i)}
							<small><strong>{r.title}</strong>{[by(byWhat(r.holder, groups)), untilText(r.until), r.why && `“${r.why}”`, itself && usedText(r.usedAt)].filter(Boolean).map((t) => `, ${t}`).join('')}</small>
						{:else}
							<small>May use it{person && `, ${letIn(p.letIn, groups)}`}</small>
						{/each}
						{#each p.limits as l (l.ruleId)}
							<small>Not always: {joined(l.actions.map((a) => a.title))}. Rule <a class="underline underline-offset-2" href="/admin/rules/rule?rule={l.ruleId}">“{rules.get(l.ruleId) ?? 'that is gone'}”</a></small>
						{/each}
					</div>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="quiet">{person ? 'They may use no program yet.' : 'It opens no program yet.'}</p>
	{/if}
</Section>
