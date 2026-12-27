<script lang="ts">
	// Confirms one act of an administrator with a passkey or a new code.
	import KeyRound from '@lucide/svelte/icons/key-round';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { errorText, factor } from '#lib/api.js';
	import { createForm } from '#lib/form.js';
	import type { Factors } from '#lib/gen/idp/v1/factor_pb.js';
	import { passkeysWork, usePasskey } from './passkey.js';
	import { code as schema } from './schema.js';

	let { number, factors, done }: { number: string; factors: Factors; done: () => unknown } = $props();

	const passkey = $derived(factors.passkeys.length > 0 && passkeysWork());
	let error = $state('');
	let touching = $state(false);

	const { form, errors, submitting, enhance } = createForm(
		schema,
		{ code: '' },
		async ({ code }) => {
			error = '';
			await factor.confirmAct({ act: number, proof: { case: 'code', value: code } });
			done();
		},
		{ failed: (message) => (error = message) }
	);
	const busy = $derived(touching || $submitting);

	async function touch() {
		error = '';
		touching = true;
		try {
			const { options } = await factor.askAct({ act: number });
			await factor.confirmAct({ act: number, proof: { case: 'answer', value: await usePasskey(options) } });
			done();
		} catch (err) {
			error = errorText(err);
		} finally {
			touching = false;
		}
	}
</script>

<div class="grid gap-4">
	{#if error}
		<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
	{/if}
	{#if passkey}
		<Button disabled={busy} onclick={touch}><KeyRound />{touching ? 'Waiting for your device…' : 'Confirm with a passkey'}</Button>
	{/if}
	{#if factors.appAddedAt}
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="New code from your app" errors={$errors.code}>
				{#snippet children(attrs)}
					<Input type="text" name="code" inputmode="numeric" autocomplete="one-time-code" bind:value={$form.code} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" variant={passkey ? 'outline' : 'default'} disabled={busy}>{$submitting ? 'Checking…' : 'Confirm'}</Button>
		</form>
	{:else if !passkey}
		<p class="text-sm text-muted-foreground">This browser cannot use your passkey. Do this in one that can.</p>
	{/if}
</div>
