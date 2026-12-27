<script lang="ts">
	// What works in place of somebody: keys, apps, and what agents ask for.
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import Bot from '@lucide/svelte/icons/bot';
	import Hand from '@lucide/svelte/icons/hand';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import Plug from '@lucide/svelte/icons/plug';
	import Plus from '@lucide/svelte/icons/plus';
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { joined } from '#lib/admin/effect.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import { agent } from '#lib/api.js';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { dayAndTime } from '#lib/format.js';
	import type { Key, KeyAction, KeyProgram, Wish } from '#lib/gen/idp/v1/agent_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { about } from './keys.js';
	import More from './More.svelte';
	import NewKey from './NewKey.svelte';
	import Row from './Row.svelte';

	const loaded = new Loaded(async () => {
		const all = await agent.listKeys({});
		return { ...all, at: new Map(all.programs.map((p) => [p.id, p])) };
	});
	onMount(() => void loaded.load());

	let question = $state<Question | null>(null);
	/** The question is about a new secret; whether the old one goes on for a day. */
	let renewing = $state(false);
	let keep = $state(true);
	let made = $state({ key: '', name: '' });

	/** What a wish is about; undefined if the program or the action is gone. */
	function wanted(w: Wish, at: Map<string, KeyProgram>): { program: KeyProgram; action: KeyAction } | undefined {
		const program = at.get(w.programId);
		const action = program?.actions.find((a) => a.name === w.action);
		return program && action && { program, action };
	}
	function whyNot({ program, action }: { program: KeyProgram; action: KeyAction }): string {
		const roles = action.roles.length ? ` It is part of ${joined(action.roles.map((r) => `“${r}”`))}` : '';
		const help = program.help.length ? `${roles ? ', which' : ' '} ${joined(program.help)} can give you` : '';
		return `You cannot do this in ${program.name} yourself, so there is nothing that you could allow.${roles}${help}${roles || help ? '.' : ''}`;
	}

	const change = (k: Key) => goto(`/account/key?id=${k.id}`);
	function renew(k: Key) {
		[renewing, keep] = [true, true];
		question = {
			title: `A new secret for “${k.name}”?`,
			text: 'It may do the same as before. You put the new secret where the old one was.',
			button: 'Make it',
			go: () => loaded.act(async () => (made = { key: (await agent.newKeySecret({ id: k.id, version: k.version, keep })).key, name: k.name }), 'The new secret works')
		};
	}
	function end(k: Key) {
		renewing = false;
		const go = () => loaded.act(() => agent.endKey({ id: k.id }), k.app ? `“${k.name}” is not connected any more` : `“${k.name}” is gone`);
		if (k.ended) return go();
		const text = k.app ? 'The app can do nothing in your place any more. It can ask you to connect it again.' : 'It stops working at once, and it cannot be brought back.';
		question = { title: `End “${k.name}”?`, text, button: 'End it', go };
	}
	const can = (k: Key) => [
		{ name: k.ended ? 'Let it go on' : 'Change', go: () => change(k) },
		...(k.app || k.ended ? [] : [{ name: 'New secret', go: () => renew(k) }]),
		{ name: k.ended ? 'Remove' : 'End', go: () => end(k) }
	];
</script>

{#if loaded.value}
	{@const { keys, programs, wishes, at } = loaded.value}
	<Section id="keys" title="Keys and agents">
		{#snippet acts()}
			{#if programs.length}<Button variant="ghost" size="sm" class="act" href="/account/key"><Plus />Make a key</Button>{/if}
		{/snippet}
		<ul class="rows">
			{#each wishes as w (w.id)}
				{@const it = wanted(w, at)}
				{@const asks = `“${keys.find((k) => k.id === w.keyId)?.name}” asks`}
				<Row
					icon={Hand}
					tone="todo"
					title={it ? `${asks} to do more in ${it.program.name}: ${it.action.title}` : `${asks} for something that is not there any more`}
					text="{it && !it.action.mine ? `${whyNot(it)} ` : ''}{dayAndTime(timestampDate(w.askedAt!))}, in its own words: “{w.why}”"
				>
					{#snippet acts()}
						{#if it?.action.mine}<Button size="sm" disabled={loaded.busy} onclick={() => loaded.act(() => agent.grantWish({ id: w.id }), 'It may do that now')}>Allow</Button>{/if}
						<Button variant="ghost" size="sm" class="act min-w-6" disabled={loaded.busy} onclick={() => loaded.act(() => agent.refuseWish({ id: w.id }), 'It cannot ask for that again for 30 days')}>No</Button>
					{/snippet}
				</Row>
			{/each}
			{#each keys as k (k.id)}
				<Row icon={k.app ? Plug : k.agent ? Bot : KeyRound} title={k.name} text={about(k, at)}>
					{#snippet acts()}<More of="“{k.name}”" disabled={loaded.busy} acts={can(k)} />{/snippet}
				</Row>
			{:else}
				<Row
					icon={Bot}
					title="Nothing works in your place"
					text={programs.length
						? 'With a key, a script or an agent such as Claude can use programs for you: as much as you choose, and never more than you can do yourself.'
						: 'No program that you use here lets agents or scripts in yet.'}
				/>
			{/each}
		</ul>
	</Section>
{/if}

<Ask bind:question>
	{#if renewing}
		<div class="flex items-center gap-2">
			<Checkbox id="keep-old" bind:checked={keep} />
			<Label for="keep-old" class="font-normal">The old one works for another day</Label>
		</div>
	{/if}
</Ask>
<NewKey {...made} done={() => (made = { key: '', name: '' })} />
