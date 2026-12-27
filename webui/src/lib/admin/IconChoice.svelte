<script lang="ts">
	// The sign of a program, as people see it on the way there.
	import { icons } from '#lib/look/icons.js';
	import { noFill } from '#lib/no-fill.js';

	let { value = $bindable() }: { value: string } = $props();
	const name = $props.id();
	const choices = $derived([['', undefined] as const, ...Object.entries(icons)]);
	/** "car-front" becomes "car front". */
	const said = (icon: string) => icon.replaceAll('-', ' ') || 'None: the first letter of the name';
</script>

<fieldset class="grid gap-2">
	<legend class="mb-2 text-sm font-medium">Icon</legend>
	<div class="flex flex-wrap gap-1.5">
		{#each choices as [icon, Icon] (icon)}
			<label
				title={said(icon)}
				class="grid size-9 cursor-pointer place-items-center rounded-md border text-sm hover:bg-accent has-checked:border-primary has-checked:bg-accent has-checked:ring-1 has-checked:ring-primary has-focus-visible:ring-3 has-focus-visible:ring-ring/50"
			>
				<input type="radio" class="sr-only" {name} value={icon} bind:group={value} aria-label={said(icon)} {...noFill()} />
				{#if Icon}<Icon size={18} />{:else}A{/if}
			</label>
		{/each}
	</div>
	<p class="text-xs text-muted-foreground">People see it when they sign in to the program and on their account page.</p>
</fieldset>
