<script lang="ts">
	// What a program tells somebody, as it says itself, and the address that it
	// knows them by.
	import ArrowUpRight from '@lucide/svelte/icons/arrow-up-right';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import Choose from '#lib/components/Choose.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { Address } from '#lib/gen/idp/v1/address_pb.js';
	import type { OwnProgram } from '#lib/gen/idp/v1/notification_pb.js';
	import type { MailWay, WaysPreset } from '#lib/gen/idp/v1/ways_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { devicesOf, partsOf, type Said } from './places.js';
	import WaysForm from './WaysForm.svelte';

	let {
		program,
		said,
		addresses,
		busy,
		again,
		knowsBy,
		choosePreset,
		choose,
		choosePush
	}: {
		program: OwnProgram;
		said: Said;
		addresses: Address[];
		busy: boolean;
		again: () => unknown;
		knowsBy: (address: string) => unknown;
		choosePreset: (preset: WaysPreset) => unknown;
		choose: (kind: string, way: { listed: boolean; mail: MailWay }) => unknown;
		choosePush: (kind: string, push: boolean) => unknown;
	} = $props();

	const primary = $derived(addresses.find((a) => a.primary)?.id ?? '');
	const known = $derived(addresses.some((a) => a.id === program.addressId) ? program.addressId : primary);
</script>

{#if said.is === 'there'}
	{@const { ways, link } = said}
	{#if ways.withoutMail}<p class="place-note">{program.name} sends no mails at the moment. What you choose here counts once it does.</p>{/if}
	{#if ways.withPush}
		<p class="place-note">
			<span>
				{devicesOf(program.name, ways.devices)}
				{#if link}<a href={link} target="_blank" rel="noopener" class="underline underline-offset-4">{ways.devices ? 'Add or remove one there' : 'Sign one up there'}</a>.{/if}
			</span>
		</p>
	{/if}
	<WaysForm
		of="of-{program.id}"
		place={program.name}
		preset={ways.preset}
		parts={partsOf(ways)}
		always={ways.always}
		push={ways.withPush}
		disabled={busy}
		{choosePreset}
		choose={(kind, { push, ...change }) => {
			if (push !== undefined) return choosePush(kind, push);
			const { listed, mail } = ways.ways.find((w) => w.kind === kind)!;
			return choose(kind, { listed, mail, ...change });
		}}
	/>
	{#if link}
		<p class="text-sm"><a href={link} target="_blank" rel="noopener" class="place-link">The same page in {program.name}<ArrowUpRight size={15} /></a></p>
	{/if}
{:else if said.is === 'asked'}
	<p class="place-note" aria-live="polite">Asking {program.name} …</p>
{:else if said.is === 'away'}
	<div class="place-note">
		<p>{program.name} is not reached at the moment, so nothing can be changed here. What it tells you goes on as before.</p>
		<Button variant="outline" size="sm" disabled={busy} onclick={() => again()}><RefreshCw />Try again</Button>
	</div>
{:else if said.is === 'own'}
	<p class="place-note">What {program.name} tells you is set in {program.name} itself.</p>
{:else}
	<p class="place-note">{program.name} does not know your account yet. Sign in there once, then this can be set here.</p>
{/if}

{#if program.takesAddress && addresses.length > 1}
	<Section id="of-{program.id}-address" title="The address it knows">
		<Choose
			class="w-full max-w-96"
			aria-label="The address that {program.name} knows"
			options={addresses.map((a) => [a.id, a.primary ? `${a.email} (primary)` : a.email] as const)}
			disabled={busy}
			bind:value={() => known, (id) => void (id !== known && knowsBy(id === primary ? '' : id))}
		/>
		<p class="quiet mt-3 max-w-prose text-sm">idp tells {program.name} this address. If your account there has an address of its own, that one counts, for its mails as well.</p>
	</Section>
{/if}
