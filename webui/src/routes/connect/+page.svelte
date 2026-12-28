<script lang="ts">
	// An app wants to work in a program in place of whoever is signed in. What
	// it asks for, the server remembers; the address says nothing that could be
	// believed.
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import ConfirmDialog from '#lib/account/ConfirmDialog.svelte';
	import { actionsOf, levelOf, toLimits, untilOf, withLevel } from '#lib/account/keys.js';
	import Lasting from '#lib/account/Lasting.svelte';
	import MayIn from '#lib/account/MayIn.svelte';
	import { key as schema } from '#lib/account/schema.js';
	import { agent, errorText } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { createForm } from '#lib/form.js';
	import type { LookAtAppResponse } from '#lib/gen/idp/v1/agent_pb.js';
	import { Level } from '#lib/gen/idp/v1/rights_pb.js';
	import Door from '#lib/look/Door.svelte';
	import { session } from '#lib/session.svelte.js';

	const request = $derived(page.url.searchParams.get('request') ?? '');

	let it = $state.raw<LookAtAppResponse | null>(null);
	let over = $state(false);
	let error = $state('');
	let leaving = $state(false);

	onMount(async () => {
		try {
			await session.load();
			const found = await agent.lookAtApp({ request });
			$form.name = found.name;
			if (found.program) $form.may = withLevel([], found.program.id, found.level === Level.CHANGE ? 'change' : 'read');
			it = found;
			wait();
		} catch (err) {
			error = errorText(err);
			over = true;
		}
	});

	/** A click that was on its way to something else is no yes: the page may have been put under it (T13). */
	let ready = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;
	function wait() {
		ready = false;
		clearTimeout(timer);
		timer = setTimeout(() => (ready = true), 1000);
	}

	/** Back to the app, with the answer. */
	async function answer(call: () => Promise<{ address: string }>) {
		error = '';
		leaving = true;
		try {
			location.assign((await call()).address);
		} catch (err) {
			leaving = false;
			throw err;
		}
	}
	const failed = (message: string) => (error = message);
	const { form, errors, submitting, enhance } = createForm(
		schema,
		{ name: '', agent: true, app: true, until: '90', day: '', may: [] as string[] },
		(f) => answer(() => confirm.around(() => agent.connectApp({ request, name: f.name, until: untilOf(f), limit: toLimits(f.may)[0] }))),
		{ failed }
	);
	const refuse = () => answer(() => agent.refuseApp({ request })).catch((err: unknown) => failed(errorText(err)));
	const busy = $derived($submitting || leaving);

	const program = $derived(it?.program);
	// By its host, never by its name: that says whatever the app wants (T56).
	const title = $derived(
		over ? 'This does not work' : !it ? 'One moment…' : program ? `Let an app from ${it.host} use ${program.name} for you?` : `The app from ${it.host} cannot be connected`
	);
	const nothing = $derived(!!program && levelOf($form.may, program.id) !== 'some' && !actionsOf($form.may, program.id).length && !program.actions.some((a) => a.mine));
</script>

<svelte:window onfocus={wait} />

{#snippet text()}
	{#if it && program}
		It then works there in your place, {session.me?.name}: as much as you choose here, and never more than you can do yourself.
	{:else if it}
		Nothing is wrong with your account. This is for whoever looks after the app or the program: “{it.trouble}”.
	{:else if over}
		Go back to the app and begin once more.
	{/if}
{/snippet}

<Door {title} {text} {error} goal={program ? { id: program.id, name: program.name, icon: program.icon } : null} person={{ email: session.me?.email, confirmed: true, name: session.me?.name }}>
	{#if it}
		<dl class="facts">
			<dt>The app comes from</dt>
			<dd><strong><bdi>{it.host}</bdi></strong></dd>
			<dt>It calls itself</dt>
			<dd><bdi>{it.app}</bdi></dd>
			<dt>The answer goes to</dt>
			<dd>{#if it.onThisComputer}a program <strong>on this computer</strong>{:else}<strong><bdi>{it.back}</bdi></strong>{/if}</dd>
		</dl>
	{/if}
	{#if it && program}
		<p class="door-warn">Did you start this yourself just now, in the app? If somebody sent you a link that led here, say no.</p>
		<form method="POST" novalidate use:enhance>
			<MayIn {program} bind:may={$form.may} disabled={busy} />
			{#if $errors.may?._errors?.length}<p class="text-sm text-destructive" role="alert">{$errors.may._errors[0]}</p>{/if}
			<Lasting bind:until={$form.until} bind:day={$form.day} app errors={$errors.day} disabled={busy} />
			<Button type="submit" disabled={busy || nothing || !ready}>{busy ? 'One moment…' : 'Yes, let it in'}</Button>
			<Button type="button" variant="outline" disabled={busy} onclick={refuse}>No</Button>
		</form>
		<p class="door-foot"><span class="quiet">You can end it whenever you want: Account, Keys and agents.</span></p>
	{:else if it}
		<Button disabled={busy} onclick={refuse}>Back to the app</Button>
	{:else if over}
		<Button variant="outline" onclick={() => goto('/account')}>To my account</Button>
	{/if}
</Door>
<ConfirmDialog />
