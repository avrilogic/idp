<script lang="ts">
	// What people say about themselves: a photo, their name and their addresses.
	// A new address counts after its code was typed in.
	import Bell from '@lucide/svelte/icons/bell';
	import Camera from '@lucide/svelte/icons/camera';
	import Languages from '@lucide/svelte/icons/languages';
	import Mail from '@lucide/svelte/icons/mail';
	import Plus from '@lucide/svelte/icons/plus';
	import UserRound from '@lucide/svelte/icons/user-round';
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { address, errorText, me } from '#lib/api.js';
	import { createForm } from '#lib/form.js';
	import { when } from '#lib/format.js';
	import { noFill } from '#lib/no-fill.js';
	import type { Address } from '#lib/gen/idp/v1/address_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { session } from '#lib/session.svelte.js';
	import CodeInput from './CodeInput.svelte';
	import { confirm } from './confirm.svelte.js';
	import { languages } from './languages.js';
	import More from './More.svelte';
	import type { Overview } from './overview.svelte.js';
	import { square } from './photo.js';
	import RenameDialog from './RenameDialog.svelte';
	import Row from './Row.svelte';
	import { address as addressSchema, mailCode } from './schema.js';

	let { overview }: { overview: Overview } = $props();

	let addresses = $state<Address[]>([]);
	/** Where mails go, if there is a choice. */
	const mailed = $derived(addresses.length > 1 ? addresses.find((a) => a.mails)?.email : '');
	let busy = $state(false);
	let adding = $state(false);
	let sent = $state<{ codeId: string; email: string } | null>(null);

	async function load() {
		({ addresses } = await address.listAddresses({}));
	}
	async function act(what: () => Promise<unknown>, said = '') {
		busy = true;
		try {
			await what();
			if (said) toast.success(said);
			await load();
		} catch (err) {
			toast.error(errorText(err));
		} finally {
			busy = false;
		}
	}
	onMount(() => void act(async () => {}));

	const newAddress = createForm(
		addressSchema,
		{ email: '' },
		async ({ email }) => {
			// The question who it is comes in a dialog of its own.
			adding = false;
			try {
				const { codeId } = await confirm.around(() => address.askAddress({ email }));
				sent = { codeId, email };
			} finally {
				adding = true;
			}
		},
		{ reset: true }
	);
	const code = createForm(
		mailCode,
		{ code: '' },
		async ({ code }) => {
			await address.confirmAddress({ codeId: sent!.codeId, code });
			toast.success('Address added');
			adding = false;
			await load();
		},
		{ reset: true }
	);
	const { form: addressForm, errors: addressErrors, submitting: asking, enhance: addressEnhance } = newAddress;
	const { form: codeForm, errors: codeErrors, submitting: confirming, enhance: codeEnhance } = code;

	const makePrimary = ({ id }: Address) =>
		act(async () => {
			await confirm.around(() => address.setPrimaryAddress({ id }));
			await session.load();
		}, 'Programs now know you by this address');
	let naming = $state<string | null>(null);
	async function rename(name: string) {
		await me.setName({ name });
		await Promise.all([session.load(), overview.load()]);
		toast.success('Name saved');
	}

	const language = $derived(session.me?.language ?? '');
	const speak = (tag: string) =>
		act(
			async () => {
				await me.setLanguage({ language: tag });
				await session.load();
			},
			tag ? 'Programs hear it from now on' : 'Programs hear nothing of it any more'
		);

	let file: HTMLInputElement;
	/** Asks for a picture; the pass and others have a button for it, too. */
	export const choosePhoto = () => file.click();
	const setPhoto = (photo: () => Promise<Uint8Array<ArrayBuffer>>, said: string) =>
		act(async () => {
			await me.setPhoto({ photo: await photo() });
			await Promise.all([overview.loadPhoto(), overview.load()]);
		}, said);
	function chosen() {
		const picture = file.files?.[0];
		file.value = ''; // so that the same one can be chosen again
		if (picture) setPhoto(() => square(picture), 'Photo saved');
	}

	const remove = ({ id }: Address) => act(() => confirm.around(() => address.removeAddress({ id })), 'Address removed');
</script>

<Section id="me" title="Your name and addresses">
	{#snippet acts()}
		<Button variant="ghost" size="sm" class="act" disabled={busy} onclick={() => ((sent = null), (adding = true))}><Plus />Add an address</Button>
	{/snippet}
	<ul class="rows">
		<Row icon={UserRound} title={session.me?.name ?? ''} text="Your name. Programs hear it when you sign in there">
			{#snippet acts()}
				<Button variant="ghost" size="sm" class="act" disabled={busy} aria-label="Change your name" onclick={() => (naming = session.me?.name ?? '')}>Change</Button>
			{/snippet}
		</Row>
		<Row icon={Camera} title={overview.photo ? 'Your photo' : 'No photo yet'} text="Only you see it, here in idp">
			{#snippet acts()}
				<Button variant="ghost" size="sm" class="act" disabled={busy} aria-label={overview.photo ? 'Change your photo' : 'Choose a photo'} onclick={choosePhoto}>
					{overview.photo ? 'Change' : 'Choose'}
				</Button>
				{#if overview.photo}
					<More of="your photo" disabled={busy} acts={[{ name: 'Remove', go: () => setPhoto(async () => new Uint8Array(), 'Photo removed') }]} />
				{/if}
			{/snippet}
		</Row>
		<Row icon={Languages} title="Your language" text="Programs that speak it can use it. idp itself speaks English">
			{#snippet acts()}
				<Choose
					class="w-40"
					size="sm"
					aria-label="Your language"
					options={languages(language)}
					disabled={busy}
					bind:value={() => language || 'none', (tag) => void (tag !== (language || 'none') && speak(tag === 'none' ? '' : tag))}
				/>
			{/snippet}
		</Row>
		{#each addresses as a (a.id)}
			<Row
				icon={Mail}
				title={a.email}
				text={a.recoveryUntil
					? `Removed. Until ${when(a.recoveryUntil)} it can still open the way back`
					: a.primary
						? 'Programs know you by this one'
						: a.mails
							? 'You can sign in with it, too, and mails go there'
							: 'You can sign in with it, too'}
			>
				{#snippet mark()}{#if a.primary}<Badge variant="secondary">Primary</Badge>{/if}{/snippet}
				{#snippet acts()}
					{#if !a.primary && !a.recoveryUntil}
						<More
							of={a.email}
							disabled={busy}
							acts={[
								{ name: 'Make primary', go: () => makePrimary(a) },
								{ name: 'Remove', go: () => remove(a) }
							]}
						/>
					{/if}
				{/snippet}
			</Row>
		{/each}
		<Row icon={Bell} title="What you are told" text="In idp and by mail{mailed ? `. Mails go to ${mailed}` : ''}">
			{#snippet acts()}<Button variant="ghost" size="sm" class="act" href="/account/notifications" aria-label="Change what you are told">Change</Button>{/snippet}
		</Row>
	</ul>
	<input bind:this={file} type="file" accept="image/*" class="hidden" tabindex="-1" aria-hidden="true" onchange={chosen} {...noFill()} />
</Section>

<RenameDialog bind:name={naming} title="Change your name" text="Programs hear the new one when you sign in there again." save={rename} />

<Dialog.Root bind:open={adding}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>Add an address</Dialog.Title>
			<Dialog.Description>
				{sent ? `We sent a code to ${sent.email}. It works for 10 minutes.` : 'We send a code there, to see that it is yours.'}
			</Dialog.Description>
		</Dialog.Header>
		{#if sent}
			<form class="grid gap-4" method="POST" novalidate use:codeEnhance>
				<FormField label="Code from the mail" errors={$codeErrors.code}>
					{#snippet children(attrs)}
						<CodeInput bind:value={$codeForm.code} {...attrs} />
					{/snippet}
				</FormField>
				<Button type="submit" disabled={$confirming}>Add the address</Button>
			</form>
		{:else}
			<form class="grid gap-4" method="POST" novalidate use:addressEnhance>
				<FormField label="New address" errors={$addressErrors.email}>
					{#snippet children(attrs)}
						<Input type="email" name="new-address" bind:value={$addressForm.email} {...attrs} />
					{/snippet}
				</FormField>
				<Button type="submit" disabled={$asking}>Send a code</Button>
			</form>
		{/if}
	</Dialog.Content>
</Dialog.Root>
