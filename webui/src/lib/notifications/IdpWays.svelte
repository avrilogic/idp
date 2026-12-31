<script lang="ts">
	// What idp itself tells somebody, and on which way.
	import Choose from '#lib/components/Choose.svelte';
	import type { Address } from '#lib/gen/idp/v1/address_pb.js';
	import type { Way } from '#lib/gen/idp/v1/notification_pb.js';
	import { MailWay, type WaysPreset } from '#lib/gen/idp/v1/ways_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { session } from '#lib/session.svelte.js';
	import { always, lookOf } from './kinds.js';
	import WaysForm, { type Line } from './WaysForm.svelte';

	let {
		addresses,
		preset,
		ways,
		busy,
		mailTo,
		choosePreset,
		choose
	}: {
		addresses: Address[];
		preset: WaysPreset;
		ways: Way[];
		busy: boolean;
		mailTo: (id: string) => unknown;
		choosePreset: (preset: WaysPreset) => unknown;
		choose: (way: Way, change: Partial<Pick<Way, 'listed' | 'mail' | 'addressId'>>) => unknown;
	} = $props();

	const main = $derived(addresses.find((a) => a.mails));
	const options = $derived(addresses.map((a) => [a.id, a.email] as const));
	const several = $derived(addresses.length > 1);
	const wayOf = (id: string) => ways.find((w) => String(w.kind) === id)!;
	const parts = $derived.by(() => {
		const lines = (administration: boolean) =>
			ways
				.filter((w) => w.administration === administration)
				.map(({ kind, listed, mail, mails }): Line => {
					const { icon, name = '', text = '' } = lookOf(kind);
					return { id: String(kind), icon, name, text, listed, mail, mails };
				});
		return [
			{ id: 'own', title: 'Your account', lines: lines(false) },
			...(session.me?.admin ? [{ id: 'administration', title: 'Administration', lines: lines(true) }] : [])
		];
	});
	/** The one that all mails go to is no choice of its own, so it changes along. */
	const chooseAddress = (way: Way, id: string) => choose(way, { addressId: id === main?.id ? '' : id });
	const addressOf = (way: Way) => (addresses.some((a) => a.id === way.addressId) ? way.addressId : (main?.id ?? ''));
</script>

<Section id="address" title="Where mails go">
	{#if several}
		<Choose
			class="w-full max-w-96"
			aria-label="Where mails go"
			{options}
			disabled={busy}
			bind:value={() => main?.id ?? '', (id) => void (id !== main?.id && mailTo(id))}
		/>
		<p class="quiet mt-3 max-w-prose text-sm">
			What changes how your account is opened goes to all your addresses. If somebody gets into one mailbox, the other one still warns you.
		</p>
	{:else}
		<p>
			To <b class="font-semibold">{main?.email}</b>.
			<span class="quiet">With <a href="/account#me" class="underline underline-offset-4">a second address</a> you can choose, and the other one warns you if somebody gets into this mailbox.</span>
		</p>
	{/if}
</Section>

<WaysForm
	of="idp"
	place="idp"
	{preset}
	{parts}
	always={[...always.everybody, ...(session.me?.admin ? always.admins : [])]}
	alwaysText="Nobody can switch these off. Whoever got into your account would do that first. If you change several things in a row, one mail tells them all, a few minutes later."
	disabled={busy}
	{choosePreset}
	choose={(id, change) => choose(wayOf(id), change)}
>
	{#snippet below(line)}
		{@const way = wayOf(line.id)}
		{#if several && way.mail !== MailWay.NEVER}
			<Choose
				class="w-full"
				size="sm"
				aria-label="{line.name}, to which address"
				{options}
				disabled={busy}
				bind:value={() => addressOf(way), (id) => void (id !== addressOf(way) && chooseAddress(way, id))}
			/>
		{/if}
	{/snippet}
</WaysForm>
