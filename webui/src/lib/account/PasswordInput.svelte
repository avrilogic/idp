<script lang="ts">
	// A password that can be looked at. A new one says how long it is already.
	import Check from '@lucide/svelte/icons/check';
	import Eye from '@lucide/svelte/icons/eye';
	import EyeOff from '@lucide/svelte/icons/eye-off';
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import { SHORTEST } from './schema.js';

	let {
		value = $bindable(''),
		autocomplete,
		id,
		'aria-describedby': describedby,
		...attrs
	}: {
		value?: string;
		autocomplete: 'current-password' | 'new-password';
		id?: string;
		'aria-invalid'?: true;
		'aria-describedby'?: string;
	} = $props();

	let shown = $state(false);
	const fresh = $derived(autocomplete === 'new-password');
	const long = $derived([...value].length);
</script>

<InputGroup.Root>
	<InputGroup.Input
		type={shown ? 'text' : 'password'}
		name="password"
		autocapitalize="none"
		spellcheck="false"
		{autocomplete}
		{id}
		bind:value
		aria-describedby={[describedby, fresh && `${id}-length`].filter(Boolean).join(' ') || undefined}
		{...attrs}
	/>
	<InputGroup.Addon align="inline-end">
		<InputGroup.Button size="icon-sm" aria-label={shown ? 'Hide the password' : 'Show the password'} aria-pressed={shown} onclick={() => (shown = !shown)}>
			{#if shown}<EyeOff />{:else}<Eye />{/if}
		</InputGroup.Button>
	</InputGroup.Addon>
</InputGroup.Root>
{#if fresh}
	<p id="{id}-length" class="flex items-center gap-1.5 text-sm text-muted-foreground">
		{#if long >= SHORTEST}
			<Check class="size-4 text-success" />Long enough
		{:else}
			{long} of {SHORTEST} characters. Four words in a row are easy to remember.
		{/if}
	</p>
{/if}
