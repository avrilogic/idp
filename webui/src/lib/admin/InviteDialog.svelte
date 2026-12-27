<script lang="ts">
	import { toast } from 'svelte-sonner';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import Choices from './Choices.svelte';
	import Effect from './Effect.svelte';
	import { groupNames } from './names.js';
	import { invitation } from './schema.js';
	import { Weighing } from './weighing.svelte.js';

	let {
		open = $bindable(),
		groups,
		send
	}: {
		open: boolean;
		groups: { id: string; name: string }[];
		send: (email: string, groupIds: string[], seen: bigint) => Promise<unknown>;
	} = $props();

	let chosen = $state.raw<string[]>([]);
	// Whom it goes to makes no difference to what they will get.
	const weighing = new Weighing(() => (open && chosen.length ? { case: 'invite', value: { groupIds: chosen } } : null));
	const { form, errors, submitting, enhance } = createForm(
		invitation,
		{ email: '' },
		async ({ email }) => {
			await send(email, chosen, weighing.seen);
			open = false;
			chosen = [];
		},
		{
			reset: true,
			failed(message) {
				toast.error(message);
				weighing.renew();
			}
		}
	);
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>Invite somebody</Dialog.Title>
			<Dialog.Description>They get a mail with a link to open an account. It works for 14 days.</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="E-mail" errors={$errors.email}>
				{#snippet children(attrs)}
					<Input type="email" name="invite" bind:value={$form.email} {...attrs} />
				{/snippet}
			</FormField>
			{#if groups.length}
				<div class="grid gap-2">
					<p class="text-sm font-medium">Groups</p>
					<Choices label="Groups" all={groups} bind:chosen disabled={$submitting} />
				</div>
			{/if}
			<Effect {weighing} groups={groupNames(groups)} />
			<Button type="submit" disabled={$submitting || (weighing.asked && !weighing.ready)}>{$submitting ? 'Sending…' : 'Send the invitation'}</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
