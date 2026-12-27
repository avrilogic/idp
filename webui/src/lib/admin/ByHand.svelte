<script lang="ts">
	// A new program whose addresses, id and secret somebody carries over.
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import type { Snippet } from 'svelte';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { program } from '#lib/api.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { createForm } from '#lib/form.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import { Proof } from '#lib/gen/idp/v1/program_pb.js';
	import { lines, newProgram, type NewProgram } from './schema.js';
	import SettingsFields from './SettingsFields.svelte';
	import ToEnter from './ToEnter.svelte';

	let { choice }: { /** Between this and a line. */ choice: Snippet } = $props();

	const PROOFS = { secret: Proof.SECRET, key: Proof.KEY, nothing: Proof.NOTHING };
	const proofs = [
		['secret', 'With a secret (most programs)'],
		['key', 'It signs with a key of its own'],
		['nothing', 'Not at all: it runs in the browser or on the phone']
	] as const;
	const empty: NewProgram = {
		name: '',
		icon: '',
		id: '',
		redirects: '',
		afterLogout: '',
		backchannelLogout: '',
		rs256: false,
		pkceOptional: false,
		mayType: false,
		mayMove: false,
		proof: 'secret',
		key: ''
	};
	let added = $state<{ id: string; name: string; secret: string } | null>(null);

	const { form, errors, submitting, enhance } = createForm(newProgram, empty, async (v) => {
		const settings = {
			name: v.name,
			icon: v.icon,
			redirects: lines(v.redirects),
			afterLogout: lines(v.afterLogout),
			backchannelLogout: v.backchannelLogout,
			rs256: v.rs256,
			pkceOptional: v.pkceOptional && v.proof === 'secret',
			mayType: v.mayType && v.proof !== 'nothing',
			mayMove: v.mayMove && v.proof !== 'nothing'
		};
		const call = { id: v.id, settings, proof: PROOFS[v.proof], key: v.proof === 'key' ? v.key : '' };
		const { secret } = await confirm.around((how) => program.addProgram(call, how), `Add the program ${v.name}`);
		added = { id: v.id, name: v.name, secret };
	});
</script>

<svelte:head><title>New program · Administration</title></svelte:head>

<div class="page-head">
	<a href="/admin/programs" class="page-back"><ArrowLeft size={16} />Programs</a>
	<!-- As people will see it. -->
	<Tile program={{ id: $form.id, name: $form.name || '?', icon: $form.icon }} size={64} />
	<div class="page-title">
		<h1>{added ? added.name : $form.name || 'New program'}</h1>
		<p>{added ? 'It is there. One step is missing: who may use it.' : 'People will see this sign and name when they sign in to it.'}</p>
	</div>
</div>

{#if added}
	<Section
		id="enter"
		title="Enter this in the program"
		text={added.secret && 'The secret is shown only now. Lost it? Then make a new one on the program’s page.'}
	>
		<div class="grid gap-4">
			<ToEnter id={added.id} secret={added.secret} />
			<Button class="justify-self-start" href="/admin/programs/{added.id}">Next: who may use it</Button>
		</div>
	</Section>
{:else}
	{@render choice()}
	<Section id="new" title="What it is">
		<form class="grid max-w-2xl gap-5" method="POST" novalidate use:enhance>
			<SettingsFields bind:form={$form} errors={$errors} secret={$form.proof === 'secret'} proves={$form.proof !== 'nothing'} />
			<FormField label="Client ID" errors={$errors.id}>
				{#snippet children(attrs)}
					<Input type="text" name="client" class="font-mono" autocapitalize="none" spellcheck="false" placeholder="nextcloud" bind:value={$form.id} {...attrs} />
					<p class="text-sm text-muted-foreground">How the program calls itself here. It cannot be changed later.</p>
				{/snippet}
			</FormField>
			<FormField label="How it proves that it is itself" errors={$errors.proof}>
				{#snippet children(attrs)}
					<Choose class="w-full" options={proofs} bind:value={() => $form.proof, (v) => ($form.proof = v as NewProgram['proof'])} {...attrs} />
				{/snippet}
			</FormField>
			{#if $form.proof === 'key'}
				<FormField label="Its public key" errors={$errors.key}>
					{#snippet children(attrs)}
						<Textarea class="font-mono" rows={4} placeholder={'{"kty": "EC", …}'} bind:value={$form.key} {...attrs} />
						<p class="text-sm text-muted-foreground">As a JWK, without the private part.</p>
					{/snippet}
				</FormField>
			{/if}
			<Button class="justify-self-start" type="submit" disabled={$submitting}>{$submitting ? 'Adding…' : 'Add the program'}</Button>
		</form>
	</Section>
{/if}
