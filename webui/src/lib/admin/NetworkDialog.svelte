<script lang="ts">
	// Gives addresses a name. A rule may name it already: then it says what changes.
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import type { MessageInitShape } from '@bufbuild/protobuf';
	import type { NetworkSchema } from '#lib/gen/idp/v1/rights_pb.js';
	import Effect from './Effect.svelte';
	import { lines, network as schema } from './schema.js';
	import { Weighing } from './weighing.svelte.js';

	type Network = MessageInitShape<typeof NetworkSchema>;
	let {
		network = $bindable(),
		used,
		groups,
		address,
		save
	}: {
		/** The one to change, without an id a new one; null closes the dialog. */
		network: Network | null;
		/** Whether a rule names it. */
		used: boolean;
		groups: Map<string, string>;
		/** Where the administrator is. */
		address: string;
		save: (network: Network, seen: bigint) => Promise<unknown>;
	} = $props();

	let refused = $state('');
	const { form, errors, submitting, enhance } = createForm(
		schema,
		{ name: '', ranges: '' },
		async ({ name, ranges }) => {
			refused = '';
			if (network) await save({ id: network.id, name, ranges: lines(ranges) }, weighing.seen);
			network = null;
		},
		{
			failed(message) {
				refused = message;
				weighing.renew();
			}
		}
	);
	$effect(() => {
		if (!network) return;
		$form = { name: network.name ?? '', ranges: (network.ranges ?? []).join('\n') };
		refused = '';
	});
	const ranges = $derived(lines($form.ranges).join('\n'));
	const weighing = new Weighing(() => (used && network && ranges ? { case: 'setNetwork', value: { network: { id: network.id, name: network.name, ranges: lines(ranges) } } } : null));
</script>

<Dialog.Root bind:open={() => !!network, (open) => !open && (network = null)}>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>{network?.id ? 'Change this network' : 'New network'}</Dialog.Title>
			<Dialog.Description>Whoever comes from one of these addresses counts as being there.{address ? ` You are at ${address}.` : ''}</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="Name" errors={$errors.name}>
				{#snippet children(attrs)}<Input type="text" name="network-name" placeholder="Home" bind:value={$form.name} {...attrs} />{/snippet}
			</FormField>
			<FormField label="Addresses, one or a range in each line" errors={$errors.ranges}>
				{#snippet children(attrs)}<Textarea class="font-mono" rows={3} name="ranges" placeholder={'192.168.0.0/16\n2001:db8:12::/48'} bind:value={$form.ranges} {...attrs} />{/snippet}
			</FormField>
			<Effect {weighing} {groups} />
			{#if refused}<p class="text-sm text-destructive" role="alert">{refused}</p>{/if}
			<Button type="submit" disabled={$submitting || (weighing.asked && !weighing.ready)}>Save</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
