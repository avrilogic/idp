<script lang="ts">
	// A new outpost: its name, then the line that joins it.
	import { toast } from 'svelte-sonner';
	import { goto } from '$app/navigation';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { outpost } from '#lib/api.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import OutpostLine from '#lib/admin/OutpostLine.svelte';
	import Page from '#lib/admin/Page.svelte';
	import { outpostName } from '#lib/admin/schema.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import Section from '#lib/look/Section.svelte';

	const loaded = new Loaded(() => outpost.listOutposts({}));
	let made = $state.raw<{ id: string; line: string } | null>(null);

	const { form, errors, submitting, enhance } = createForm(outpostName, { name: '' }, async ({ name }) => {
		made = await confirm.around((how) => outpost.addOutpost({ name }, how), `Add the outpost ${name}`);
	});
	async function joined() {
		toast.success('It has joined. Now say what it guards.');
		await goto(`/admin/outposts/${made!.id}`);
	}
</script>

<Page title="New outpost" text="It joins with one line. Nobody carries a secret." {loaded} back={{ href: '/admin/outposts', text: 'Outposts' }}>
	{#snippet children({ possible })}
		{#if made}
			<Section id="line" title="Its line"><OutpostLine id={made.id} line={made.line} {joined} /></Section>
		{:else if possible}
			<Section id="name" title="What it is called" text="Only you see it. The place where it stands is a good name.">
				<form class="grid max-w-md gap-5" method="POST" novalidate use:enhance>
					<FormField label="Name" errors={$errors.name}>
						{#snippet children(attrs)}<Input type="text" name="outpost" placeholder="Home" bind:value={$form.name} {...attrs} />{/snippet}
					</FormField>
					<Button class="justify-self-start" type="submit" disabled={$submitting}>{$submitting ? 'Making…' : 'Make its line'}</Button>
				</form>
			</Section>
		{:else}
			<p class="quiet">
				Outposts join at an internal address, and this idp has none yet. Whoever looks after the machine sets it up (docu/configuration.md, “Internal
				address”).
			</p>
		{/if}
	{/snippet}
</Page>
