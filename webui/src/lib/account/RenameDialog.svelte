<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import { oneName } from './schema.js';

	let {
		name = $bindable(),
		title,
		text,
		save
	}: {
		/** The name until now; null closes the dialog. */
		name: string | null;
		title: string;
		text: string;
		save: (name: string) => Promise<unknown>;
	} = $props();

	const { form, errors, submitting, enhance } = createForm(oneName, { name: '' }, async (values) => {
		await save(values.name);
		name = null;
	});
	$effect(() => {
		if (name !== null) $form.name = name;
	});
</script>

<Dialog.Root bind:open={() => name !== null, (open) => !open && (name = null)}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>{title}</Dialog.Title>
			<Dialog.Description>{text}</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="Name" errors={$errors.name}>
				{#snippet children(attrs)}
					<Input type="text" name="name" bind:value={$form.name} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>Save</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
