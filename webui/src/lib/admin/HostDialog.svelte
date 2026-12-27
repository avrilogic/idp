<script lang="ts" module>
	import type { HostForm } from './schema.js';

	/** A host to guard; with a program it is there already. */
	export interface Editing {
		program?: string;
		values: HostForm;
	}
</script>

<script lang="ts">
	// How an outpost guards a host.
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { createForm } from '#lib/form.js';
	import { noHost } from './outposts.js';
	import { newHost } from './schema.js';

	let {
		host = $bindable(),
		save
	}: {
		/** Null closes the dialog. */
		host: Editing | null;
		save: (program: string | undefined, values: HostForm) => Promise<unknown>;
	} = $props();
	const id = $props.id();

	let refused = $state('');
	const { form, errors, submitting, enhance } = createForm(
		newHost,
		noHost,
		async (values) => {
			refused = '';
			if (host) await save(host.program, values);
			host = null;
		},
		{ failed: (message) => (refused = message) }
	);
	$effect(() => {
		if (!host) return;
		$form = { ...host.values };
		refused = '';
	});
	const names = [
		{ field: 'user', label: 'User name', like: 'Remote-User' },
		{ field: 'person', label: 'Name', like: 'Remote-Name' },
		{ field: 'mail', label: 'E-mail address', like: 'Remote-Email' },
		{ field: 'groups', label: 'Groups', like: 'Remote-Groups' }
	] as const;
	const named = $derived(names.some(({ field }) => host?.values[field]));
</script>

<Dialog.Root bind:open={() => !!host, (open) => !open && (host = null)}>
	<Dialog.Content class="max-h-[90dvh] overflow-y-auto sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>{host?.program ? `How ${host.values.name} is guarded` : 'Guard a host'}</Dialog.Title>
			<Dialog.Description>
				{host?.program ? host.values.host : 'It becomes a program here, and nobody may use it until you say who. The reverse proxy asks the outpost about it.'}
			</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-5" method="POST" novalidate use:enhance>
			{#if !host?.program}
				<FormField label="Name" errors={$errors.name}>
					{#snippet children(attrs)}<Input type="text" name="program" placeholder="Wiki" bind:value={$form.name} {...attrs} />{/snippet}
				</FormField>
				<FormField label="Address" errors={$errors.host}>
					{#snippet children(attrs)}
						<Input type="text" name="guarded" class="font-mono" placeholder="https://wiki.example.org" bind:value={$form.host} {...attrs} />
						<p class="text-xs text-muted-foreground">As people open it. It cannot be changed later.</p>
					{/snippet}
				</FormField>
			{/if}
			<FormField label="Open to everybody" errors={$errors.free}>
				{#snippet children(attrs)}
					<Textarea class="font-mono" rows={2} name="free" placeholder={'/health\n/api/*'} bind:value={$form.free} {...attrs} />
					<p class="text-xs text-muted-foreground">
						Can stay empty. Paths that need no sign-in, one in each line. Whoever knows the address gets in there: only for what has keys of its own, or no
						secrets.
					</p>
				{/snippet}
			</FormField>
			<details class="text-sm" open={named}>
				<summary class="cursor-pointer text-muted-foreground">Headers that the app reads</summary>
				<div class="mt-3 grid gap-4">
					<p class="text-xs text-muted-foreground">
						The app always gets X-Idp-User, X-Idp-Name, X-Idp-Email and X-Idp-Groups. If it wants the same under other names, write them here, and let the
						proxy remove them from what comes from outside.
					</p>
					<div class="grid gap-4 sm:grid-cols-2">
						{#each names as { field, label, like } (field)}
							<FormField {label} errors={$errors[field]}>
								{#snippet children(attrs)}<Input type="text" name="header-{field}" class="font-mono" placeholder={like} bind:value={$form[field]} {...attrs} />{/snippet}
							</FormField>
						{/each}
					</div>
				</div>
			</details>
			<div class="flex items-start gap-2">
				<Checkbox id="{id}-sensitive" bind:checked={$form.sensitive} />
				<Label for="{id}-sensitive" class="grid gap-1 font-normal">
					Close it soon when idp is away
					<small class="text-muted-foreground">After 15 minutes. Otherwise whoever is signed in stays in for a day.</small>
				</Label>
			</div>
			{#if refused}<p class="text-sm text-destructive" role="alert">{refused}</p>{/if}
			<Button type="submit" disabled={$submitting}>{host?.program ? 'Save' : 'Guard it'}</Button>
		</form>
	</Dialog.Content>
</Dialog.Root>
