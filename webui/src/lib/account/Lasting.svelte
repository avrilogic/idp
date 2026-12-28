<script lang="ts">
	// How long a key lasts.
	import type { Timestamp } from '@bufbuild/protobuf/wkt';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Input } from '#lib/components/ui/input/index.js';
	import { spansFor } from './keys.js';

	let {
		until = $bindable(),
		day = $bindable(),
		app = false,
		before,
		errors,
		disabled = false
	}: { until: string; day: string; /** One that connects itself. */ app?: boolean; /** When it ends as it is now. */ before?: Timestamp; /** About the day. */ errors?: string[]; disabled?: boolean } = $props();
</script>

<div class="grid gap-3">
	<FormField label="How long">
		{#snippet children(attrs)}<Choose class="w-full" options={spansFor(app, before)} {disabled} bind:value={until} {...attrs} />{/snippet}
	</FormField>
	{#if until === 'date'}
		<FormField label="The last day" {errors}>
			{#snippet children(attrs)}<Input type="date" name="last-day" bind:value={day} {disabled} {...attrs} />{/snippet}
		</FormField>
	{/if}
</div>
