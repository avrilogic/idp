<script lang="ts">
	// Another service that people can sign in with: what idp is known by there.
	import { upstream as api } from '#lib/api.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import type { UpstreamSetting } from '#lib/gen/idp/v1/upstream_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Copy from './Copy.svelte';
	import type { Loaded } from './loaded.svelte.js';
	import { upstream as schema } from './schema.js';

	let {
		upstream,
		redirect,
		loaded
	}: { upstream: UpstreamSetting; redirect: string; /** The page, to be shown anew. */ loaded: Loaded<unknown> } = $props();

	let removing = $state(false);
	const { form, errors, submitting, enhance } = createForm(
		schema,
		// svelte-ignore state_referenced_locally
		{ clientId: upstream.clientId, clientSecret: '' },
		async (values) => {
			const { issuer, name } = upstream;
			await loaded.save((how) => api.setUpstream({ issuer, ...values }, how), 'Settings saved', `Let people sign in with ${name}`);
			$form.clientSecret = '';
		}
	);
	const people = $derived(upstream.people === 1n ? 'One person is' : `${upstream.people} people are`);
</script>

<Section id="upstream-{upstream.name.toLowerCase()}" title="Sign in with {upstream.name}">
	{#snippet text()}
		{#if upstream.id}
			{people} linked to it. Everybody links it under Account; nobody is linked by their address.
		{:else}
			Off. Register idp at {upstream.name} as a web application with this address, and enter what you get there.
		{/if}
	{/snippet}
	<div class="grid gap-4">
		<dl><Copy label="Redirect address" value={redirect} /></dl>
		<form class="grid gap-4" method="POST" novalidate use:enhance>
			<FormField label="Client ID" errors={$errors.clientId}>
				{#snippet children(attrs)}
					<Input type="text" name="upstream-client" spellcheck="false" bind:value={$form.clientId} {...attrs} />
				{/snippet}
			</FormField>
			<FormField label={upstream.id ? 'Client secret (empty: as before)' : 'Client secret'} errors={$errors.clientSecret}>
				{#snippet children(attrs)}
					<Input type="password" name="upstream-proof" bind:value={$form.clientSecret} {...attrs} />
				{/snippet}
			</FormField>
			<div class="flex gap-2">
				<Button type="submit" size="sm" disabled={$submitting}>Save</Button>
				{#if upstream.id}<Button size="sm" variant="ghost" disabled={$submitting} onclick={() => (removing = true)}>Turn off</Button>{/if}
			</div>
		</form>
	</div>
</Section>

<AlertDialog.Root bind:open={removing}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Turn off signing in with {upstream.name}?</AlertDialog.Title>
			<AlertDialog.Description>
				{people} linked to it. All links are removed; whoever has no other way comes back by mail.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action onclick={() => loaded.act(() => api.removeUpstream({ id: upstream.id }), `${upstream.name} is off`)}>
				Turn off
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
