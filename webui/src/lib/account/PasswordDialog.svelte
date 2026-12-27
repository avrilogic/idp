<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import { session } from '#lib/session.svelte.js';
	import PasswordInput from './PasswordInput.svelte';
	import { newPassword } from './schema.js';

	let { open = $bindable(), save }: { open: boolean; save: (password: string) => Promise<unknown> } = $props();

	const { form, errors, submitting, enhance } = createForm(
		newPassword,
		{ password: '' },
		async ({ password }) => {
			await save(password);
			open = false;
		},
		{ reset: true }
	);
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>New password</Dialog.Title>
			<Dialog.Description>Other browsers are signed out.</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<!-- So that a password manager knows whose it is. -->
			<input type="hidden" autocomplete="username" value={session.me?.email} />
			<FormField label="New password" errors={$errors.password}>
				{#snippet children(attrs)}
					<PasswordInput autocomplete="new-password" bind:value={$form.password} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>Save password</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
