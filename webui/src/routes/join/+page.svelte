<script lang="ts">
	// Opens an account: with the link of an invitation (its token is behind the
	// #, which browsers send nowhere), or with any address if the tenant is open.
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { arriveWith } from '#lib/account/arrive.js';
	import ElsewhereButtons from '#lib/account/ElsewhereButtons.svelte';
	import CodeInput from '#lib/account/CodeInput.svelte';
	import { waitingProgram, waits } from '#lib/account/goal.js';
	import PasswordInput from '#lib/account/PasswordInput.svelte';
	import { address, mailCode, newAccount } from '#lib/account/schema.js';
	import { leave } from '#lib/account/trip.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { page } from '$app/state';
	import { errorText, isStale, join, signIn } from '#lib/api.js';
	import { createForm } from '#lib/form.js';
	import Door from '#lib/look/Door.svelte';
	import type { Moment } from '#lib/look/way.js';
	import type { Upstream } from '#lib/gen/idp/v1/signin_pb.js';

	let token = $state('');
	let tenant = $state('');
	let email = $state('');
	/** The number of the code that was sent. */
	let codeId = $state('');
	/** The code, once it was found right. */
	let proven = $state('');
	let goal = $state(waits(page.url.search));
	let error = $state('');
	/** `closed`: accounts are opened by invitation only. */
	let step = $state<'loading' | 'over' | 'closed' | 'ready'>('loading');
	let busy = $state(false);
	let upstreams = $state<Upstream[]>([]);

	// Again when the link is opened in the tab that is already here: then only
	// what is behind the # changes.
	async function look() {
		error = codeId = proven = '';
		token = location.hash.slice(1);
		if (!token) return (step = 'ready');
		try {
			({ email, tenantName: tenant } = await join.lookAtInvitation({ token }));
			step = 'ready';
		} catch (err) {
			error = errorText(err);
			step = 'over';
		}
	}
	onMount(async () => {
		waitingProgram(page.url.search).then((program) => (goal = program));
		await look();
		if (step !== 'ready') return;
		// Without it the page works, too.
		const offer = await signIn.beginAttempt({}).catch(() => null);
		if (offer && !offer.openSignUp && !token) return (step = 'closed');
		upstreams = offer?.upstreams ?? [];
	});

	async function elsewhere(u: Upstream) {
		error = '';
		busy = true;
		try {
			const { attempt } = await signIn.beginAttempt({});
			const { address } = await signIn.askUpstream({ attempt, upstream: u.id });
			await leave(address, { for: 'sign in', search: page.url.search, invitation: token });
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}

	async function sendCode() {
		error = '';
		busy = true;
		try {
			const again = !!codeId;
			({ codeId } = await join.askJoinCode(token ? { token } : { email }));
			$codeForm.code = '';
			// The first time the page itself says so.
			if (again) toast.success('A new code is on its way');
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}

	const failed = (message: string) => (error = message);
	const stranger = createForm(address, { email: '' }, async (values) => {
		email = values.email;
		await sendCode();
	});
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
		newAccount,
		{ name: '', password: '' },
		async (values) => {
			error = '';
			try {
				await join.join({ ...values, codeId, code: proven });
			} catch (err) {
				// Too late: back to the step before, for a new one.
				if (isStale(err)) proven = '';
				throw err;
			}
			await arriveWith(email, values.password);
		},
		{ failed }
	);
	const { form: addressForm, errors: addressErrors, enhance: addressEnhance } = stranger;
	const { form: codeForm, errors: codeErrors, submitting: checking, enhance: codeEnhance } = code;
	const { form, errors, submitting, enhance } = account;

	const moment = $derived<Moment | undefined>(
		step === 'closed' || step === 'over' ? undefined : proven ? 'name' : codeId ? 'code' : 'address'
	);
	const title = $derived(proven ? 'Your name and a password' : codeId ? 'Look into your mail' : 'Open an account');
</script>

<svelte:window onhashchange={look} />

{#snippet text()}
	{#if moment === 'code'}
		We sent a code to <strong>{email}</strong>. It works for 10 minutes.
	{:else if moment === 'address'}
		{#if tenant}You are invited to {tenant}.{/if}
		{#if token && email}Your account will have the address <strong>{email}</strong>. We send a code there first.
		{:else if !token}It opens {goal ? `${goal.name} and ` : ''}all {goal ? 'other ' : ''}programs here.{/if}
	{/if}
{/snippet}

<Door {title} text={moment === 'code' || moment === 'address' ? text : undefined} {error} {moment} {goal} {tenant} person={{ email, confirmed: !!proven, name: proven && $form.name }}>
	{#if step === 'closed'}
		<p>Accounts here are opened by invitation. If you have one, sign in.</p>
		<Button href="/signin{page.url.search}">Sign in</Button>
	{:else if proven}
		<form method="POST" novalidate use:enhance>
			<FormField label="Your name" errors={$errors.name}>
				{#snippet children(attrs)}
					<Input type="text" name="your-name" bind:value={$form.name} {...attrs} />
				{/snippet}
			</FormField>
			<!-- So that a password manager knows whose it is. -->
			<input type="hidden" autocomplete="username" value={email} />
			<FormField label="Password, at least 15 characters" errors={$errors.password}>
				{#snippet children(attrs)}
					<PasswordInput autocomplete="new-password" bind:value={$form.password} {...attrs} />
				{/snippet}
			</FormField>
			<Button type="submit" disabled={$submitting}>
				{$submitting ? 'Opening…' : goal ? `Open the account and go to ${goal.name}` : 'Open the account'}
			</Button>
		</form>
	{:else if codeId}
		<form method="POST" novalidate use:codeEnhance>
			<FormField label="Code from the mail" errors={$codeErrors.code}>
				{#snippet children(attrs)}<CodeInput bind:value={$codeForm.code} {...attrs} />{/snippet}
			</FormField>
			<Button type="submit" disabled={busy || $checking}>{$checking ? 'Checking…' : 'Continue'}</Button>
		</form>
		<p class="door-foot">
			<button type="button" disabled={busy || $checking} onclick={sendCode}>Send a new code</button>
			{#if !token}<button type="button" class="quiet" onclick={() => (error = codeId = '')}>Another address</button>{/if}
		</p>
	{:else if step === 'ready'}
		{#if token}
			<Button disabled={busy} onclick={sendCode}>Send me the code</Button>
		{:else}
			<form method="POST" novalidate use:addressEnhance>
				<FormField label="E-mail" errors={$addressErrors.email}>
					{#snippet children(attrs)}
						<Input type="email" name="email" autocomplete="username" bind:value={$addressForm.email} {...attrs} />
					{/snippet}
				</FormField>
				<Button type="submit" disabled={busy}>Send me a code</Button>
			</form>
		{/if}
		{#if upstreams.length}<div class="or">or</div>{/if}
		<ElsewhereButtons {upstreams} disabled={busy} go={elsewhere} />
	{/if}
	{#if (step === 'ready' && !codeId) || step === 'over'}
		<p class="door-foot"><a href="/signin{page.url.search}">I have an account</a></p>
	{/if}
</Door>
