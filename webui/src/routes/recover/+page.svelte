<script lang="ts">
	// For people who cannot sign in. Without a token: asks for a link by mail.
	// With one, behind the #: sets a new password. It is used up by the button
	// and not by opening the page, because mail scanners open links.
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { arriveWith } from '#lib/account/arrive.js';
	import PasswordInput from '#lib/account/PasswordInput.svelte';
	import { address, wayBack } from '#lib/account/schema.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { errorText, recovery } from '#lib/api.js';
	import { createForm } from '#lib/form.js';
	import Door from '#lib/look/Door.svelte';

	let token = $state('');
	let account = $state<{ email: string; needsCode: boolean } | null>(null);
	let error = $state('');
	let step = $state<'loading' | 'ask' | 'sent' | 'set'>('loading');

	// Again when the link is opened in the tab that is already here: then only
	// what is behind the # changes.
	async function look() {
		error = '';
		token = location.hash.slice(1);
		if (!token) return (step = 'ask');
		try {
			account = await recovery.lookAtLink({ token });
			step = 'set';
		} catch (err) {
			error = errorText(err);
			step = 'ask';
		}
	}
	onMount(look);

	const failed = (message: string) => (error = message);
	const asking = createForm(
		address,
		{ email: '' },
		async (values) => {
			error = '';
			await recovery.askLink(values);
			step = 'sent';
		},
		{ failed }
	);
	const setting = createForm(
		wayBack,
		{ code: '', password: '' },
		async (values) => {
			error = '';
			await recovery.setPasswordByLink({ ...values, token });
			await arriveWith(account!.email, values.password);
		},
		{ failed }
	);
	const { form: askForm, errors: askErrors, submitting: askSubmitting, enhance: askEnhance } = asking;
	const { form, errors, submitting, enhance } = setting;
</script>

<svelte:window onhashchange={look} />

<Door
	title={step === 'set' ? 'Set a new password' : 'Cannot sign in?'}
	text={step === 'set' ? account?.email : 'We send you a link to set a new password.'}
	{error}
>
	{#if step === 'set' && account}
		<form method="POST" novalidate use:enhance>
			<!-- So that a password manager knows whose it is. -->
			<input type="hidden" autocomplete="username" value={account.email} />
			{#if account.needsCode}
				<FormField label="Recovery code, or code from your app" errors={$errors.code}>
					{#snippet children(attrs)}
						<Input type="text" name="code" autocomplete="one-time-code" autocapitalize="none" spellcheck="false" bind:value={$form.code} {...attrs} />
					{/snippet}
				</FormField>
			{/if}
			<FormField label="New password, at least 15 characters" errors={$errors.password}>
				{#snippet children(attrs)}
					<PasswordInput autocomplete="new-password" bind:value={$form.password} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>{$submitting ? 'Saving…' : 'Save and sign in'}</Button>
			<p class="text-xs text-muted-foreground">All browsers that are signed in to your account are signed out.</p>
		</form>
	{:else if step === 'sent'}
		<p class="text-sm">
			If there is an account for <span class="font-medium break-all">{$askForm.email}</span>, a mail is on its way. The link works
			for an hour.
		</p>
		<p class="text-sm text-muted-foreground">
			Did you lose your passkey, your app and your recovery codes? Then ask your administrator.
		</p>
	{:else if step === 'ask'}
		<form method="POST" novalidate use:askEnhance>
			<FormField label="E-mail" errors={$askErrors.email}>
				{#snippet children(attrs)}
					<Input type="email" name="email" autocomplete="username" bind:value={$askForm.email} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$askSubmitting}>{$askSubmitting ? 'Sending…' : 'Send me a link'}</Button>
		</form>
	{/if}
	{#if step !== 'loading'}
		<p class="door-foot"><a href="/signin{page.url.search}">To the sign-in page</a></p>
	{/if}
</Door>
