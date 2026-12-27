<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import { groupName } from './schema.js';

	let {
		group = $bindable(),
		save
	}: {
		/** The one to name, without an id a new one; null closes the dialog. */
		group: { id?: string; name: string } | null;
		save: (id: string | undefined, name: string) => Promise<unknown>;
	} = $props();

	const { form, errors, submitting, enhance } = createForm(groupName, { name: '' }, async ({ name }) => {
		if (group) await save(group.id, name);
		group = null;
	});
	$effect(() => {
		if (group) $form.name = group.name;
	});
</script>

<Dialog.Root bind:open={() => !!group, (open) => !open && (group = null)}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>{group?.id ? 'Rename this group' : 'New group'}</Dialog.Title>
			<Dialog.Description>
				{group?.id ? 'Programs that go by the name will not know the new one.' : 'People that belong together, like “family”.'}
			</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="Name of the group" errors={$errors.name}>
				{#snippet children(attrs)}
					<Input type="text" name="group" bind:value={$form.name} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>Save</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
