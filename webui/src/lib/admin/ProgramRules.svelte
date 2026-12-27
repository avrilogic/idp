<script lang="ts">
	// The rules that a program is under, and whether it knows where people are
	// (US8.3).
	import Fence from '@lucide/svelte/icons/fence';
	import { rights as calls } from '#lib/api.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import type { ProgramRights, Rule } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';
	import AskWeighed, { type WeighedQuestion } from './AskWeighed.svelte';
	import type { Loaded } from './loaded.svelte.js';
	import { sentence, type Names } from './rule.js';

	let {
		rights,
		program,
		rules,
		names,
		loaded
	}: {
		rights: ProgramRights;
		/** What it is called here. */
		program: string;
		/** Those about it. */
		rules: Rule[];
		names: Names;
		loaded: Loaded<unknown>;
	} = $props();

	const id = $derived(rights.programId);
	let question = $state<WeighedQuestion | null>(null);

	function say(yes: boolean) {
		question = {
			title: yes ? `Does ${program} know where people are?` : `Networks no longer count in ${program}?`,
			text: yes
				? 'Only say yes if it reads the address of the person, also behind a proxy. If it takes that of the proxy, everybody seems to be in the same place: at home, if the proxy is.'
				: 'There it is then as if everybody were elsewhere.',
			button: yes ? 'Yes, it does' : 'They do not count',
			change: { case: 'setKnowsWhere', value: { programId: id, yes } },
			go: (seen) => loaded.act((how) => calls.setKnowsWhere({ programId: id, yes, seen }, how), yes ? `Networks count in ${program}` : `Networks do not count in ${program}`, `Say whether networks count in ${program}`)
		};
	}
</script>

<Section id="where" title="Rules" text="They take away again what roles allow.">
	<div class="grid gap-5">
		{#if rules.length}
			<ul class="rows">
				{#each rules as r (r.id)}
					<li class="goes">
						<span class="row-icon"><Fence /></span>
						<div><b><a href="/admin/rules/rule?rule={r.id}">{r.name}</a></b><small>{sentence(r, names)}</small></div>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="quiet">None is about {program}.</p>
		{/if}
		<div class={['flex items-start gap-3', rules.length && 'pb-4']}>
			<Switch id="knows-where" class="mt-0.5" disabled={loaded.busy} bind:checked={() => rights.knowsWhere, say} />
			<Label for="knows-where" class="block font-normal">
				It knows where people are
				<span class="mt-1 block text-xs text-muted-foreground">
					{rights.heard?.tellsWhere ? 'It says so when it asks for its rights.' : 'It has never said where somebody is. As long as that is so, nobody there is in any network.'}
				</span>
			</Label>
		</div>
	</div>
</Section>

<AskWeighed bind:question groups={names.groups} here={id} />
