<script lang="ts">
	// Makes the line that connects a program, and waits until the program has used it.
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { errorText, pairing } from '#lib/api.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Spinner } from '#lib/components/ui/spinner/index.js';
	import { createForm } from '#lib/form.js';
	import { when } from '#lib/format.js';
	import { PairingState, type Pairing } from '#lib/gen/idp/v1/pairing_pb.js';
	import Copy from './Copy.svelte';
	import { lengths, newLine } from './schema.js';

	let {
		renews,
		connected
	}: {
		/** It is there already and gets a new key. */
		renews?: { id: string; name: string };
		/** Gets the id of the program. */
		connected: (program: string) => unknown;
	} = $props();

	/** Milliseconds between two looks. */
	const PACE = 2000;

	let line = $state('');
	let made = $state.raw<Pairing | null>(null);
	/** Why it does not look any more. */
	let stopped = $state('');
	const open = $derived(made?.state === PairingState.OPEN);

	const { form, errors, submitting, enhance } = createForm(newLine, { name: '', host: '', minutes: '60' }, async (v) => {
		const call = { name: v.name, host: v.host, minutes: Number(v.minutes), renews: renews?.id ?? '' };
		const what = renews ? `Make a line that connects ${renews.name} anew` : `Make a line that connects ${v.name || 'a new program'}`;
		const answer = await confirm.around((how) => pairing.newKey(call, how), what);
		[line, made, stopped] = [answer.line, answer.pairing!, ''];
	});

	const look = async (id: string) => {
		const { pairing: now } = await pairing.getPairing({ id });
		if (made?.id !== id) return;
		made = now!;
		if (now!.state === PairingState.USED) await connected(now!.programId);
	};
	const again = async (id: string) => {
		try {
			await confirm.around(() => look(id));
			stopped = '';
		} catch (err) {
			stopped = errorText(err);
		}
	};
	// It asks no question by itself: when idp wants to know again who it is, it stops and says so.
	$effect(() => {
		if (!open || stopped) return;
		const id = made!.id;
		const timer = setInterval(() => {
			if (!document.hidden) look(id).catch((err) => (stopped = errorText(err)));
		}, PACE);
		return () => clearInterval(timer);
	});

	const withdraw = async (id: string) => {
		try {
			await confirm.around(() => pairing.withdraw({ id }));
			made = null;
		} catch (err) {
			stopped = errorText(err);
		}
	};
</script>

{#if !made}
	<form class="grid max-w-2xl gap-5" method="POST" novalidate use:enhance>
		{#if !renews}
			<FormField label="Name" errors={$errors.name}>
				{#snippet children(attrs)}
					<Input type="text" name="program" bind:value={$form.name} {...attrs} />
					<p class="text-xs text-muted-foreground">Can stay empty: then it is called as it calls itself.</p>
				{/snippet}
			</FormField>
			<FormField label="Where it runs" errors={$errors.host}>
				{#snippet children(attrs)}
					<Input type="text" name="host" class="font-mono" placeholder="https://notes.example.org" bind:value={$form.host} {...attrs} />
					<p class="text-xs text-muted-foreground">Can stay empty. With an address, the line works nowhere else.</p>
				{/snippet}
			</FormField>
		{/if}
		<FormField label="How long the line works" errors={$errors.minutes}>
			{#snippet children(attrs)}
				<Choose class="w-full sm:w-60" options={lengths} bind:value={() => $form.minutes, (v) => ($form.minutes = v as typeof $form.minutes)} {...attrs} />
			{/snippet}
		</FormField>
		<Button class="justify-self-start" type="submit" size={renews ? 'sm' : 'default'} disabled={$submitting}>{$submitting ? 'Making…' : 'Make the line'}</Button>
	</form>
{:else if open}
	<div class="grid gap-4">
		<p class="text-sm">Put this line into the program. It is shown only now, and works once, until {when(made.endsAt)}.</p>
		<dl class="rounded-md border px-3"><Copy label="Line" value={line} /></dl>
		<details class="text-sm">
			<summary class="cursor-pointer text-muted-foreground">Where does it go?</summary>
			<p class="mt-2">
				Onto the program’s own page for administrators, or into its settings before it starts. In a shell or a compose file, put the line into single
				quotes.
			</p>
		</details>
		{#if made.refusedAt}
			<p role="alert" class="text-sm text-destructive">
				A program was refused at {when(made.refusedAt)}: it is not at {made.host}. The line still works for the right one.
			</p>
		{/if}
		{#if stopped}
			<p role="alert" class="text-sm">This page does not look any more whether it is connected: {stopped}</p>
		{:else}
			<p role="status" class="flex items-center gap-2 text-sm text-muted-foreground"><Spinner /> Waiting for the program. This page goes on by itself.</p>
		{/if}
		<div class="flex flex-wrap gap-2">
			{#if stopped}<Button size="sm" onclick={() => again(made!.id)}>Look again</Button>{/if}
			<Button variant="outline" size="sm" onclick={() => withdraw(made!.id)}>Withdraw the line</Button>
		</div>
	</div>
{:else if made.state === PairingState.USED}
	<p role="status" class="flex items-center gap-2 text-sm"><Spinner /> It is connected.</p>
{:else}
	<div class="grid justify-items-start gap-3">
		<p role="alert" class="text-sm">The line does not work any more, and no program has used it.</p>
		<Button size="sm" onclick={() => (made = null)}>Make another one</Button>
	</div>
{/if}
