<script lang="ts">
	// How a program is connected: what it said about itself, what is proved, and
	// connecting it anew.
	import { Button } from '#lib/components/ui/button/index.js';
	import { when } from '#lib/format.js';
	import { type Program, Proof } from '#lib/gen/idp/v1/program_pb.js';
	import type { HolderRights } from '#lib/gen/idp/v1/rights_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Connect from './Connect.svelte';
	import { elsewhere } from './effect.js';
	import type { Loaded } from './loaded.svelte.js';
	import { toast } from 'svelte-sonner';

	let {
		program,
		may,
		loaded
	}: {
		program: Program;
		/** What it may do in others. */
		may: HolderRights[];
		loaded: Loaded<unknown>;
	} = $props();
	const c = $derived(program.connection);
	const name = $derived(program.settings?.name ?? program.id);
	const address = $derived(new URL(program.settings!.redirects[0]!).origin);
	const can: Record<string, string> = {
		link: 'connect accounts it has with those here',
		keep: 'leave name and password to idp',
		change_here: 'let people change them there'
	};
	let anew = $state(false);

	async function connected() {
		anew = false;
		toast.success(`${name} is connected anew`);
		await loaded.load();
	}
</script>

{#snippet row(label: string, value: string, more = '')}
	<div class="py-1.5 sm:flex sm:gap-3">
		<dt class="shrink-0 text-sm text-muted-foreground sm:w-28">{label}</dt>
		<dd class="min-w-0 text-sm break-words">{value}{#if more}<small class="block text-muted-foreground">{more}</small>{/if}</dd>
	</div>
{/snippet}

<Section
	id="connection"
	title={c ? 'It connected itself' : 'Let it connect itself'}
	text={c ? 'Nobody has carried a secret.' : 'If it is made with idp-kit: one line instead of the values below, and a key that nobody has seen.'}
>
	<div class="grid gap-4">
		{#if c}
			<dl class="divide-y">
				{@render row(
					'Address',
					address,
					c.provedAt ? `Proved: somebody signed in there on ${when(c.provedAt)}.` : 'Not proved yet: nobody has signed in there since it connected.'
				)}
				{@render row('Connected', when(c.connectedAt))}
				{#if c.software}{@render row('Software', `${c.software} ${c.softwareVersion}`, 'As it says itself.')}{/if}
				{#if c.accounts.length}
					{@render row('It says it can', c.accounts.map((a) => can[a] ?? a).join(', '), 'This only says so. Nothing is switched on by it.')}
				{/if}
			</dl>
		{/if}
		{#if anew}
			<p class="text-sm">
				As soon as {name} uses the line, its {program.proof === Proof.KEY ? 'key' : 'secret'} from before does not count any more. Who may use it, and
				all roles, stay.
			</p>
			{#if may.length}
				<p class="text-sm"><b>Whoever uses the line gets this, too:</b> {name} is {elsewhere(may)}.</p>
			{/if}
			<Connect renews={{ id: program.id, name }} {connected} />
		{:else}
			<Button class="justify-self-start" variant="outline" size="sm" onclick={() => (anew = true)}>{c ? 'Connect anew' : 'Make a line'}</Button>
		{/if}
	</div>
</Section>
