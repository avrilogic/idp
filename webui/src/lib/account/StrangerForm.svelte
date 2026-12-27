<script lang="ts">
	// Somebody whom another service knows, but nobody here: opens an account
	// for them, or says what else they can do.
	import * as Alert from '#lib/components/ui/alert/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { errorText, isStale, join } from '#lib/api.js';
	import { createForm } from '#lib/form.js';
	import type { Stranger } from '#lib/gen/idp/v1/signin_pb.js';
	import CodeInput from './CodeInput.svelte';
	import { linkedAccount, linkedAccountWithCode } from './schema.js';

	let {
		attempt,
		stranger,
		invitation = '',
		done
	}: { attempt: string; stranger: Stranger; invitation?: string; done: () => unknown } = $props();

	// Whoever was invited at another address proves that one. All of this is
	// settled when the form appears.
	// svelte-ignore state_referenced_locally
	const wantsCode = !!invitation || !stranger.certain;
	// svelte-ignore state_referenced_locally
	const may = stranger.mayJoin || !!invitation;
	let error = $state('');
	let codeId = $state('');
	let busy = $state(false);

	async function sendCode() {
		error = '';
		busy = true;
		try {
			({ codeId } = await join.askJoinCode(invitation ? { token: invitation } : { email: stranger.email }));
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}
	const { form, errors, submitting, enhance } = createForm(
		wantsCode ? linkedAccountWithCode : linkedAccount,
		// svelte-ignore state_referenced_locally
		{ name: stranger.name, code: '' },
		async (values) => {
			error = '';
			try {
				await join.join({ ...values, codeId, attempt });
			} catch (err) {
				if (isStale(err)) $form.code = '';
				throw err;
			}
			await done();
		},
		{ failed: (message) => (error = message) }
	);
</script>

{#if error}
	<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
{/if}
<p class="text-sm">If you have an account here, sign in another way and link this one under Account.</p>
{#if !may}
	<p class="text-sm text-muted-foreground">New accounts are by invitation only.</p>
{:else if wantsCode && !codeId}
	<Button disabled={busy} onclick={sendCode}>Open an account: send me a code</Button>
{:else}
	<form class="grid gap-4" method="POST" novalidate use:enhance>
		{#if wantsCode}
			<FormField label="Code from the mail" errors={$errors.code}>
				{#snippet children(attrs)}
					<CodeInput bind:value={$form.code} {...attrs} />
				{/snippet}
			</FormField>
		{/if}
		<FormField label="Your name" errors={$errors.name}>
			{#snippet children(attrs)}
				<Input type="text" name="your-name" bind:value={$form.name} {...attrs} />
			{/snippet}
		</FormField>
		<Button type="submit" disabled={$submitting}>{$submitting ? 'Opening…' : 'Open an account'}</Button>
	</form>
{/if}
