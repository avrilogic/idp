<script lang="ts">
	// What rules take away again, the networks they name, and where they hold
	// (US8).
	import Fence from '@lucide/svelte/icons/fence';
	import NetworkIcon from '@lucide/svelte/icons/network';
	import { people, rights } from '#lib/api.js';
	import { count } from '#lib/admin/access.js';
	import AskWeighed, { type WeighedQuestion } from '#lib/admin/AskWeighed.svelte';
	import { joined } from '#lib/admin/effect.js';
	import { fromHolder, read } from '#lib/admin/holder.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { groupNames, namesOf } from '#lib/admin/names.js';
	import NetworkDialog from '#lib/admin/NetworkDialog.svelte';
	import Page from '#lib/admin/Page.svelte';
	import { namesIn, obeys, reach, sentence } from '#lib/admin/rule.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { ListedRule, Network } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';

	/** So many are named one by one. */
	const NAMED = 5;
	const loaded = new Loaded(async () => {
		const [all, { groups }, { programs }] = await Promise.all([rights.listRules({}), people.listGroups({}), rights.listRights({})]);
		const about = all.rules.flatMap(({ rule, concerns }) => [...rule!.these.map((h) => read(fromHolder(h))).flatMap((h) => (h.kind === 'person' ? h.id : [])), ...(concerns.length <= NAMED ? concerns : [])]);
		const actions = new Map(programs.flatMap((p) => p.actions.map((a) => [`${p.programId} ${a.name}`, a.title])));
		const names = { ...namesIn(all), groups: groupNames(groups), people: await namesOf(about), actions };
		return { ...all, names, asked: all.programs.filter((p) => p.connected) };
	});

	let naming = $state<{ id?: string; name?: string; ranges?: string[] } | null>(null);
	let question = $state<WeighedQuestion | null>(null);
	const groups = $derived(loaded.value?.names.groups ?? new Map<string, string>());

	const using = (n: { id?: string }) => (loaded.value?.rules ?? []).filter((r) => n.id && r.rule!.networkIds.includes(n.id)).map((r) => `“${r.rule!.name}”`);
	const concerned = ({ concerns }: ListedRule) => {
		if (!concerns.length) return 'takes nothing from anybody today';
		const names = concerns.length <= NAMED ? concerns.map((id) => loaded.value!.names.people.get(id) ?? 'somebody') : [];
		return `concerns ${names.length ? joined(names) : count(concerns.length, 'person', 'people')} today`;
	};
	function removeRule({ rule }: ListedRule) {
		const { id, name } = rule!;
		question = {
			title: `Remove the rule “${name}”?`,
			text: 'What it forbids is open again at once.',
			button: 'Remove',
			change: { case: 'removeRule', value: { id } },
			go: (seen) => loaded.act((how) => rights.removeRule({ id, seen }, how), `The rule “${name}” is gone`, `Remove the rule “${name}”`)
		};
	}
	function removeNetwork({ id, name }: Network) {
		question = {
			title: `Remove the network “${name}”?`,
			text: 'No rule names it.',
			button: 'Remove',
			change: { case: 'removeNetwork', value: { id } },
			go: (seen) => loaded.act((how) => rights.removeNetwork({ id, seen }, how), `The network “${name}” is gone`, `Remove the network “${name}”`)
		};
	}
</script>

<Page title="Rules" text="Roles allow, and rules only take away: whatever somebody has, a rule holds for all of it." {loaded}>
	{#snippet actions()}<Button href="/admin/rules/rule">New rule</Button>{/snippet}
	{#snippet children({ rules, networks, here, address, names, asked })}
		<Section id="rules" title={count(rules.length, 'rule', 'rules')} text="Each has to be satisfied. idp itself is not under them: you can always change them here.">
			{#if rules.length}
				<ul class="rows">
					{#each rules as r (r.rule!.id)}
						{@const { text, blind } = reach(r.rule!, asked)}
						<li class="goes">
							<span class="row-icon"><Fence /></span>
							<div>
								<b><a href="/admin/rules/rule?rule={r.rule!.id}">{r.rule!.name}</a></b>
								<p class="text-sm">{sentence(r.rule!, names)}</p>
								<small>{text} · {concerned(r)}</small>
								{#if blind.length}<small class="todo-text">No network counts yet in {joined(blind.map((p) => p.programName))}: there it is as if everybody were elsewhere.</small>{/if}
							</div>
							<div class="row-acts"><Button variant="ghost" size="sm" class="act" disabled={loaded.busy} aria-label="Remove “{r.rule!.name}”" onclick={() => removeRule(r)}>Remove</Button></div>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="quiet">There is none. A good first one: nobody can manage anything, unless from home or signed in with a passkey.</p>
			{/if}
		</Section>

		<div class="two">
			<Section id="networks" title="Networks" text="Names for addresses, so that a rule can say “from Home”.">
				{#snippet acts()}<Button variant="ghost" size="sm" class="act" onclick={() => (naming = {})}>New network</Button>{/snippet}
				{#if networks.length}
					<ul class="rows">
						{#each networks as n (n.id)}
							{@const used = using(n)}
							<li>
								<span class="row-icon"><NetworkIcon /></span>
								<div>
									<b>{n.name}{#if here.includes(n.id)}<Badge variant="secondary" class="ml-2">You are there</Badge>{/if}</b>
									<small class="break-words">{n.ranges.join(', ')}</small>
									<small>{used.length ? `In ${joined(used)}` : 'In no rule'}</small>
								</div>
								<div class="row-acts">
									<Button variant="ghost" size="sm" class="act" aria-label="Change “{n.name}”" onclick={() => (naming = n)}>Change</Button>
									{#if !used.length}<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} aria-label="Remove “{n.name}”" onclick={() => removeNetwork(n)}>Remove</Button>{/if}
								</div>
							</li>
						{/each}
					</ul>
				{:else}
					<p class="quiet">There are none yet.</p>
				{/if}
				{#if address && !here.length}<p class="quiet pt-2 pb-4 text-sm">You are at {address}{networks.length ? ', in none of them' : ''}.</p>{/if}
			</Section>
			<Section id="programs" title="Where they hold" text="In programs that take their rights from idp, as long as they do what it says.">
				{#if asked.length}
					<ul class="rows">
						{#each asked as p (p.programId)}
							{@const { good, text } = obeys(p)}
							<li class="goes">
								<span class={['row-icon', good ? 'good' : 'todo']}><Fence /></span>
								<div><b><a href="/admin/programs/{p.programId}#where">{p.programName}</a></b><small>{text}</small></div>
							</li>
						{/each}
					</ul>
				{:else}
					<p class="quiet">No program takes its rights from idp yet.</p>
				{/if}
			</Section>
		</div>
	{/snippet}
</Page>

<NetworkDialog
	bind:network={naming}
	used={!!naming && using(naming).length > 0}
	{groups}
	address={loaded.value?.address ?? ''}
	save={(network, seen) => loaded.save((how) => rights.setNetwork({ network, seen }, how), 'Network saved', `Save the network “${network.name}”`)}
/>
<AskWeighed bind:question {groups} />
