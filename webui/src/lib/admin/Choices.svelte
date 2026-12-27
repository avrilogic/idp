<script lang="ts">
	// Things to tick, as a group of checkboxes.
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Label } from '#lib/components/ui/label/index.js';

	let {
		label,
		all,
		chosen = $bindable(),
		disabled = false
	}: { label: string; all: { id: string; name: string; /** Below the name. */ note?: string }[]; chosen: string[]; disabled?: boolean } = $props();
	const id = $props.id();

	function set(which: string, on: boolean) {
		chosen = on ? [...chosen, which] : chosen.filter((c) => c !== which);
	}
</script>

<div role="group" aria-label={label} class="grid gap-x-6 gap-y-2 sm:grid-cols-2">
	{#each all as one, i (one.id)}
		<div class={['flex gap-2', one.note ? 'items-start' : 'items-center']}>
			<Checkbox
				id="{id}-{i}"
				{disabled}
				bind:checked={() => chosen.includes(one.id), (on) => set(one.id, on)}
			/>
			<Label for="{id}-{i}" class="block min-w-0 font-normal break-words">
				{one.name}{#if one.note}<span class="mt-1 block text-xs text-muted-foreground">{one.note}</span>{/if}
			</Label>
		</div>
	{/each}
</div>
