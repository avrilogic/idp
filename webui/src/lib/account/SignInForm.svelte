<script lang="ts">
	// The steps of signing in: the password and, if the account wants one, a
	// code; or a passkey at once; or another service in place of the password.
	// Whoever is signed in already (`known`) only proves again that it is them.
	import { Code, ConnectError } from '@connectrpc/connect';
	import FingerprintPattern from '@lucide/svelte/icons/fingerprint-pattern';
	import { onMount, untrack } from 'svelte';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { errorText, isStale, signIn } from '#lib/api.js';
	import { page } from '$app/state';
	import { createForm } from '#lib/form.js';
	import type { Factors } from '#lib/gen/idp/v1/factor_pb.js';
	import type { Upstream } from '#lib/gen/idp/v1/signin_pb.js';
	import ElsewhereButtons from './ElsewhereButtons.svelte';
	import PasswordInput from './PasswordInput.svelte';
	import { passkeysWork, usePasskey } from './passkey.js';
	import { code as codeSchema, signIn as passwordSchema } from './schema.js';
	import { leave, leaveInWindow, TRIPS, type Answer } from './trip.js';

	let {
		known,
		begun,
		to = '',
		hint = '',
		tenant = $bindable(''),
		openSignUp = $bindable(false),
		done
	}: {
		known?: { email: string; factors: Factors };
		/** An attempt whose first step was right already. */
		begun?: Answer;
		/** The program that waits. */
		to?: string;
		/** The address that it fills in; comes later than the form. */
		hint?: string;
		/** Whom people sign in to; known after the first answer. */
		tenant?: string;
		/** Whether anybody may open an account; known then, too. */
		openSignUp?: boolean;
		/** Called when the browser is signed in. */
		done: () => unknown;
	} = $props();

	// svelte-ignore state_referenced_locally
	const have = known?.factors;
	const passkeys = passkeysWork();
	/** What is missing after the password; null while that is still to come. */
	// svelte-ignore state_referenced_locally
	let missing = $state(
		begun?.missing ?? (have && (have.appAddedAt || have.passkeys.length) ? { app: !!have.appAddedAt, passkey: !!have.passkeys.length } : null)
	);
	let error = $state('');
	let touching = $state(false);
	let leaving = $state(false);
	// One at a time: the first sets the cookie that the second would replace.
	// svelte-ignore state_referenced_locally
	let attempt: Promise<string> | undefined = begun && Promise.resolve(begun.attempt);
	let upstreams = $state<Upstream[]>([]);
	/** The attempt that another window is busy with. */
	let away = $state('');

	function begin(): Promise<string> {
		attempt = signIn.beginAttempt({}).then((a) => {
			tenant = a.tenantName;
			openSignUp = a.openSignUp;
			upstreams = have ? a.upstreams.filter((u) => have.links.some((l) => l.upstream === u.id)) : a.upstreams;
			return a.attempt;
		});
		attempt.catch(() => (attempt = undefined)); // the next click tries again
		return attempt;
	}
	onMount(() => {
		if (!attempt) begin().catch((err) => (error = errorText(err)));
		if (!known) return;
		const channel = new BroadcastChannel(TRIPS);
		channel.onmessage = ({ data }: MessageEvent<Answer>) => {
			if (!away || data.attempt !== away) return;
			away = '';
			if (data.error) error = data.error;
			else if (data.missing) missing = data.missing;
			else done();
		};
		return () => channel.close();
	});

	/** Makes a call in the attempt, or in a new one if the page was open too long. */
	async function inAttempt<T>(call: (attempt: string) => Promise<T>): Promise<T> {
		try {
			return await call(await (attempt ?? begin()));
		} catch (err) {
			if (!isStale(err)) throw err;
			return await call(await begin());
		}
	}

	const failed = (message: string) => (error = message);
	const password = createForm(
		passwordSchema,
		// svelte-ignore state_referenced_locally
		{ email: known?.email ?? '', password: '' },
		async (values) => {
			error = '';
			const answer = await inAttempt((attempt) => signIn.tryPassword({ ...values, attempt }));
			if (answer.missing) missing = answer.missing;
			else await done();
		},
		{ failed }
	);
	const code = createForm(
		codeSchema,
		{ code: '' },
		async (values) => {
			error = '';
			try {
				await inAttempt((attempt) => signIn.tryCode({ ...values, attempt }));
			} catch (err) {
				// A new attempt knows nothing of the password.
				if (!known && ConnectError.from(err).code === Code.FailedPrecondition) missing = null;
				throw err;
			}
			await done();
		},
		{ failed }
	);
	const { form: passwordForm, errors: passwordErrors, submitting: passwordSubmitting, enhance: passwordEnhance } = password;
	const { form: codeForm, errors: codeErrors, submitting: codeSubmitting, enhance: codeEnhance } = code;
	$effect(() => {
		if (hint && !untrack(() => $passwordForm.email)) $passwordForm.email = hint;
	});
	const busy = $derived(touching || leaving || $passwordSubmitting || $codeSubmitting);

	/** Two ways fit beside each other. */
	const pair = $derived(!known && passkeys && upstreams.length === 1);

	async function elsewhere(u: Upstream) {
		error = '';
		leaving = true;
		const ask = () =>
			inAttempt(async (attempt) => {
				away = attempt;
				return (await signIn.askUpstream({ attempt, upstream: u.id })).address;
			});
		try {
			if (known) await leaveInWindow(ask);
			else await leave(await ask(), { for: 'sign in', search: page.url.search });
		} catch (err) {
			away = '';
			error = errorText(err);
		} finally {
			leaving = false;
		}
	}

	async function touch() {
		error = '';
		touching = true;
		try {
			await inAttempt(async (attempt) => {
				const { options } = await signIn.askPasskey({ attempt });
				await signIn.tryPasskey({ attempt, answer: await usePasskey(options) });
			});
			await done();
		} catch (err) {
			error = errorText(err);
		} finally {
			touching = false;
		}
	}
</script>

{#snippet passkey(variant: 'default' | 'outline', short = false)}
	<Button {variant} disabled={busy} aria-label={touching ? undefined : 'Use a passkey'} onclick={touch}>
		<FingerprintPattern />{touching ? 'Waiting…' : short ? 'Passkey' : 'Use a passkey'}
	</Button>
{/snippet}

<div class="grid gap-4">
	{#if error}
		<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
	{/if}
	{#if missing}
		{#if missing.passkey && passkeys}
			{@render passkey('default')}
			<div class="or">or</div>
		{/if}
		<form class="grid gap-4" method="POST" novalidate use:codeEnhance>
			<FormField label={missing.app ? 'Code from your app, or a recovery code' : 'Recovery code'} errors={$codeErrors.code}>
				{#snippet children(attrs)}
					<Input type="text" name="code" autocomplete="one-time-code" autocapitalize="none" spellcheck="false" bind:value={$codeForm.code} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" variant={missing.passkey && passkeys ? 'outline' : 'default'} disabled={busy}>
				{$codeSubmitting ? 'Checking…' : 'Continue'}
			</Button>
		</form>
		{#if !known && !begun}
			<p class="door-foot"><button type="button" disabled={busy} onclick={() => ((missing = null), (error = ''))}>Back</button></p>
		{/if}
	{:else}
		{#if !have || have.passwordSetAt}
			<form class="grid gap-4" method="POST" novalidate use:passwordEnhance>
				<!-- Fields a password manager may fill (constitution, IV). -->
				<FormField label="E-mail" errors={$passwordErrors.email}>
					{#snippet children(attrs)}
						<Input type="email" name="email" autocomplete="username" readonly={!!known} bind:value={$passwordForm.email} {...attrs} />
					{/snippet}
				</FormField>
				<FormField label="Password" errors={$passwordErrors.password}>
					{#snippet children(attrs)}
						<PasswordInput autocomplete="current-password" bind:value={$passwordForm.password} {...attrs} />
					{/snippet}
				</FormField>
				<Button type="submit" disabled={busy}>{$passwordSubmitting ? 'Signing in…' : known ? 'Continue' : to ? `Continue to ${to}` : 'Sign in'}</Button>
			</form>
		{/if}
		{#if (!known && passkeys) || (upstreams.length && have?.passwordSetAt)}<div class="or">or</div>{/if}
		<div class={['grid gap-3', pair && 'grid-cols-2']}>
			{#if !known && passkeys}{@render passkey('outline', pair)}{/if}
			<ElsewhereButtons {upstreams} disabled={busy} go={elsewhere} short={pair} />
		</div>
		{#if known && away && !leaving}
			<p class="text-sm text-muted-foreground" role="status">Go on in the other window. This one waits for it.</p>
		{/if}
	{/if}
</div>
