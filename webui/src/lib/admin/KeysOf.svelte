<script lang="ts">
	// What works in place of one person, or in one program in place of anybody.
	import Bot from '@lucide/svelte/icons/bot';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import Plug from '@lucide/svelte/icons/plug';
	import { about, type Named } from '#lib/account/keys.js';
	import { agent } from '#lib/api.js';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { Key, OwnedKey } from '#lib/gen/idp/v1/agent_pb.js';
	import Section from '#lib/look/Section.svelte';
	import type { Loaded } from './loaded.svelte.js';

	let {
		keys,
		programs,
		only = '',
		loaded
	}: {
		keys: OwnedKey[];
		programs: Map<string, Named>;
		/** The one program that this is about. */
		only?: string;
		loaded: Loaded<unknown>;
	} = $props();

	let question = $state<Question | null>(null);
	const here = (k: Key): Key => (only ? { ...k, limits: k.limits.filter((l) => l.programId === only) } : k);
	const end = (k: Key) =>
		(question = {
			title: `End “${k.name}”?`,
			text: `It stops working at once, ${only && k.limits.length > 1 ? 'also in the other programs, ' : ''}and cannot be brought back. Nobody is told by mail; its owner sees it under Account.`,
			button: 'End it',
			go: () => loaded.act(() => agent.endKeyOf({ id: k.id }), `“${k.name}” is gone`)
		});
</script>

<Section id="keys" title="Keys and agents" text={only ? 'They work here in place of a person, with less than that person may do.' : undefined}>
	{#if keys.length}
		<ul class="rows">
			{#each keys as { key, ownerId, ownerName } (key!.id)}
				{@const k = here(key!)}
				<li>
					<span class="row-icon">{#if k.app}<Plug />{:else if k.agent}<Bot />{:else}<KeyRound />{/if}</span>
					<div>
						<b>{k.name}{#if ownerName}<span class="font-normal">of <a class="underline underline-offset-2" href="/admin/people/{ownerId}#keys">{ownerName}</a></span>{/if}</b>
						<small>{about(k, programs)}</small>
					</div>
					<div class="row-acts"><Button variant="ghost" size="sm" class="act" disabled={loaded.busy} aria-label="End “{k.name}”" onclick={() => end(key!)}>End</Button></div>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="quiet">Nothing works in their place.</p>
	{/if}
</Section>

<Ask bind:question />
