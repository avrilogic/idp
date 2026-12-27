<script lang="ts">
	// The fields that a new program and a known one have in common.
	import FormField from '#lib/components/FormField.svelte';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import IconChoice from './IconChoice.svelte';
	import type { ProgramSettings } from './schema.js';

	let {
		form = $bindable(),
		errors,
		secret,
		proves
	}: {
		form: ProgramSettings;
		errors: { [K in keyof ProgramSettings]?: string[] };
		/** It proves itself with a secret; only then PKCE can be left out. */
		secret: boolean;
		/** It proves itself at all; only then passwords and accounts pass through it. */
		proves: boolean;
	} = $props();
	const id = $props.id();
</script>

<FormField label="Name" errors={errors.name}>
	{#snippet children(attrs)}<Input type="text" name="program" bind:value={form.name} {...attrs} />{/snippet}
</FormField>
<IconChoice bind:value={form.icon} />
<FormField label="Where people go after signing in" errors={errors.redirects}>
	{#snippet children(attrs)}
		<Textarea class="font-mono" rows={2} placeholder="https://cloud.example.org/callback" bind:value={form.redirects} {...attrs} />
		<p class="text-xs text-muted-foreground">The redirect URIs, one in each line, exactly as the program names them.</p>
	{/snippet}
</FormField>
<FormField label="Where they may go after signing out" errors={errors.afterLogout}>
	{#snippet children(attrs)}
		<Textarea class="font-mono" rows={2} bind:value={form.afterLogout} {...attrs} />
		<p class="text-xs text-muted-foreground">Can stay empty.</p>
	{/snippet}
</FormField>
<FormField label="Where it hears that somebody is signed out" errors={errors.backchannelLogout}>
	{#snippet children(attrs)}
		<Input type="text" name="backchannel" class="font-mono" bind:value={form.backchannelLogout} {...attrs} />
		<p class="text-xs text-muted-foreground">
			The back-channel logout URI. Programs with idp-kit and what an outpost guards hear it without one. In any other, whoever is
			suspended or signs out here stays signed in until the program asks again.
		</p>
	{/snippet}
</FormField>
{#if proves}
	<div class="grid gap-3 text-sm">
		<div class="flex items-start gap-2">
			<Checkbox id="{id}-type" bind:checked={form.mayType} />
			<div class="grid gap-1">
				<Label for="{id}-type" class="font-normal">People may type their password in it</Label>
				<p class="text-xs text-muted-foreground">
					It sees the password then. Whoever has a second step, or administers something anywhere, is sent here all the same.
				</p>
			</div>
		</div>
		<div class="flex items-start gap-2">
			<Checkbox id="{id}-move" bind:checked={form.mayMove} />
			<div class="grid gap-1">
				<Label for="{id}-move" class="font-normal">It may hand over accounts that it had itself, and take them back</Label>
				<p class="text-xs text-muted-foreground">Each person says yes to it here. People without an account open one that way, even without an invitation.</p>
			</div>
		</div>
	</div>
{/if}
<details class="grid gap-3 text-sm" open={form.rs256 || form.pkceOptional}>
	<summary class="cursor-pointer text-muted-foreground">For older programs</summary>
	<div class="mt-3 grid gap-3">
		<div class="flex items-start gap-2">
			<Checkbox id="{id}-rs256" bind:checked={form.rs256} />
			<Label for="{id}-rs256" class="font-normal">Sign with RS256, because it does not know ES256</Label>
		</div>
		{#if secret}
			<div class="flex items-start gap-2">
				<Checkbox id="{id}-pkce" bind:checked={form.pkceOptional} />
				<Label for="{id}-pkce" class="font-normal">Let it sign in without PKCE, because it does not know it</Label>
			</div>
		{/if}
	</div>
</details>
