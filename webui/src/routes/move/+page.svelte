<script lang="ts">
	// Somebody hands the account that they have in a program over to theirs
	// here, or takes it back. What it is about, the server remembers; the
	// address says nothing that could be believed.
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { page } from '$app/state';
	import { arrive, arriveWith } from '#lib/account/arrive.js';
	import CodeInput from '#lib/account/CodeInput.svelte';
	import { waitingUri } from '#lib/account/goal.js';
	import { waitingRequest } from '#lib/account/next.js';
	import PasswordInput from '#lib/account/PasswordInput.svelte';
	import { mailCode, movedAccount } from '#lib/account/schema.js';
	import { errorText, isStale, join, move, wantsProof } from '#lib/api.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import type { LookAtMoveResponse } from '#lib/gen/idp/v1/move_pb.js';
	import Door from '#lib/look/Door.svelte';
	import { goto } from '$app/navigation';

	const back = $derived(waitingRequest(page.url.searchParams.get('next'), page.url.origin));
	const request = $derived(waitingUri(page.url.search) ?? '');

	let it = $state<LookAtMoveResponse | null>(null);
	let over = $state(false);
	let error = $state('');
	let busy = $state(false);
	/** The number of the code that was sent, and the code once it was right. */
	let codeId = $state('');
	let proven = $state('');

	onMount(async () => {
		try {
			it = await move.lookAtMove({ request });
			$form = { name: it.name, password: '', same: it.hasPassword };
		} catch (err) {
			error = errorText(err);
			over = true;
		}
	});

	/** Runs what a button does; a refusal is shown. */
	async function act(what: () => Promise<unknown>) {
		error = '';
		busy = true;
		try {
			await what();
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}

	const signIn = () => goto('/signin' + page.url.search);
	const agree = () =>
		act(async () => {
			try {
				await move.agree({ request });
			} catch (err) {
				if (wantsProof(err)) return signIn();
				throw err;
			}
			await arrive();
		});
	const sendCode = () =>
		act(async () => {
			const again = !!codeId;
			({ codeId } = await move.askMoveCode({ request }));
			$codeForm.code = '';
			if (again) toast.success('A new code is on its way');
		});

	const failed = (message: string) => (error = message);
	const code = createForm(
		mailCode,
		{ code: '' },
		async (values) => {
			error = '';
			try {
				await join.checkJoinCode({ ...values, codeId });
			} catch (err) {
				$codeForm.code = '';
				throw err;
			}
			proven = values.code;
		},
		{ failed }
	);
	const account = createForm(
		movedAccount,
		{ name: '', password: '', same: false },
		async (values) => {
			error = '';
			let email = '';
			try {
				({ email } = await move.moveIn({ ...values, request, codeId, code: proven }));
			} catch (err) {
				// Too late: back to the step before, for a new one.
				if (isStale(err)) proven = '';
				throw err;
			}
			await arriveWith(email, values.password);
		},
		{ failed }
	);
	const { form: codeForm, errors: codeErrors, submitting: checking, enhance: codeEnhance } = code;
	const { form, errors, submitting, enhance } = account;

	const program = $derived(it && { id: it.programId, name: it.programName, icon: it.programIcon });
	const name = $derived(it?.programName ?? 'the program');
	const title = $derived(
		over
			? 'This is over'
			: it?.separate
				? `Take your account back to ${name}?`
				: proven
					? 'Your name and password'
					: codeId
						? 'Look into your mail'
						: `One account for ${name} and all programs here`
	);
</script>

{#snippet text()}
	{#if !it}
		{#if !over}One moment…{/if}
	{:else if it.separate}
		{name} then opens it with a password of its own, which you choose there next. This account ({it.myEmail}) does not
		open it any more.
	{:else if proven && $form.same}
		You keep the password that you have in {name}. It moves here.
	{:else if codeId && !proven}
		We sent a code to <strong>{it.email}</strong>. It works for 10 minutes.
	{:else if !proven && it.myEmail}
		You are signed in as <strong>{it.myEmail}</strong>. This account opens the account <strong>{it.email}</strong> in
		{name} from now on. The password that you had there is gone.
	{:else if !proven}
		You sign in here from now on, and what you have in {name} stays.
		{it.hasPassword ? 'Whoever opens an account here can keep the password from there.' : 'The password that you had there is gone.'}
	{/if}
{/snippet}

<Door {title} {text} {error} goal={over ? null : (program ?? undefined)} moment={proven ? 'name' : codeId ? 'code' : undefined} person={{ email: it?.email, confirmed: !!proven, name: proven && $form.name }}>
	{#if it?.separate}
		<Button disabled={busy} onclick={agree}>Take it back</Button>
	{:else if proven}
		<form method="POST" novalidate use:enhance>
			<FormField label="Your name" errors={$errors.name}>
				{#snippet children(attrs)}
					<Input type="text" name="your-name" bind:value={$form.name} {...attrs} />
				{/snippet}
			</FormField>
			<!-- So that a password manager knows whose it is. -->
			<input type="hidden" autocomplete="username" value={it?.email} />
			<FormField label={$form.same ? `Your password from ${name}` : 'Password, at least 15 characters'} errors={$errors.password}>
				{#snippet children(attrs)}
					<PasswordInput autocomplete={$form.same ? 'current-password' : 'new-password'} bind:value={$form.password} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>{$submitting ? 'Opening…' : `Open the account and go to ${name}`}</Button>
		</form>
		{#if it?.hasPassword}
			<p class="door-foot">
				<button type="button" disabled={$submitting} onclick={() => (($form.same = !$form.same), (error = ''))}>
					{$form.same ? 'Choose a new password' : `Keep the one from ${name}`}
				</button>
			</p>
		{/if}
	{:else if codeId}
		<form method="POST" novalidate use:codeEnhance>
			<FormField label="Code from the mail" errors={$codeErrors.code}>
				{#snippet children(attrs)}<CodeInput bind:value={$codeForm.code} {...attrs} />{/snippet}
			</FormField>
			<Button type="submit" disabled={busy || $checking}>{$checking ? 'Checking…' : 'Continue'}</Button>
		</form>
		<p class="door-foot">
			<button type="button" disabled={busy || $checking} onclick={sendCode}>Send a new code</button>
			<button type="button" class="quiet" onclick={signIn}>I have an account</button>
		</p>
	{:else if it?.myEmail}
		<Button disabled={busy} onclick={it.needsSignIn ? signIn : agree}>{it.needsSignIn ? 'Sign in once more' : 'Connect them'}</Button>
		<Button variant="outline" disabled={busy} onclick={signIn}>Use another account</Button>
	{:else if it}
		<Button disabled={busy} onclick={signIn}>I have an account here</Button>
		{#if it.email}<Button variant="outline" disabled={busy} onclick={sendCode}>Open one with {it.email}</Button>{/if}
	{/if}
	{#if back && !codeId && !over}
		<!-- The service answers this address, not this app. -->
		<p class="door-foot"><a class="quiet" href="{back}&refuse=yes" data-sveltekit-reload>Not now, back to {name}</a></p>
	{/if}
</Door>
