<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import QrCode from './QrCode.svelte';
	import { code as schema } from './schema.js';

	let {
		app = $bindable(),
		save
	}: {
		/** The seed to scan; null closes the dialog. */
		app: { secret: string; address: string } | null;
		save: (secret: string, code: string) => Promise<unknown>;
	} = $props();

	const { form, errors, submitting, enhance } = createForm(
		schema,
		{ code: '' },
		async ({ code }) => {
			if (app) await save(app.secret, code);
			app = null;
		},
		{ reset: true }
	);
</script>

<Dialog.Root bind:open={() => !!app, (open) => !open && (app = null)}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>Authenticator app</Dialog.Title>
			<Dialog.Description>Scan this with the app on your phone, then enter the code it shows.</Dialog.Description>
		</Dialog.Header>
		{#if app}
			<div class="grid justify-items-center gap-3">
				<QrCode text={app.address} label="QR code for the app" />
				<p class="text-center text-xs text-muted-foreground">
					Or type this into the app:<br />
					<code class="break-all text-foreground select-all">{app.secret.match(/.{1,4}/g)!.join(' ')}</code>
				</p>
			</div>
		{/if}
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="Code from the app" errors={$errors.code}>
				{#snippet children(attrs)}
					<Input type="text" name="code" inputmode="numeric" autocomplete="one-time-code" bind:value={$form.code} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>Switch it on</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
