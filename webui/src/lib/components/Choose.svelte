<script lang="ts">
	// One out of a few, with the select of shadcn-svelte. Never a native one.
	import * as Select from '#lib/components/ui/select/index.js';

	let {
		value = $bindable(),
		options,
		placeholder = 'Choose',
		...rest
	}: {
		value: string;
		options: readonly (readonly [value: string, name: string])[];
		/** While nothing is chosen. */
		placeholder?: string;
		id?: string;
		disabled?: boolean;
		size?: 'sm' | 'default';
		class?: string;
		'aria-label'?: string;
		'aria-invalid'?: true;
		'aria-describedby'?: string;
	} = $props();
	const name = $derived(options.find(([v]) => v === value)?.[1]);
</script>

<Select.Root type="single" bind:value items={options.map(([value, label]) => ({ value, label }))}>
	<Select.Trigger data-placeholder={name ? undefined : ''} {...rest}><span class="truncate">{name ?? placeholder}</span></Select.Trigger>
	<Select.Content>
		{#each options as [v, label] (v)}<Select.Item value={v} {label}>{label}</Select.Item>{/each}
	</Select.Content>
</Select.Root>
