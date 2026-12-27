<script lang="ts">
	// What else can be done with a row, behind three dots.
	import Ellipsis from '@lucide/svelte/icons/ellipsis';
	import { buttonVariants } from '#lib/components/ui/button/index.js';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';

	let { of, disabled, acts }: { of: string; disabled: boolean; acts: { name: string; go: () => unknown }[] } = $props();
</script>

<DropdownMenu.Root>
	<DropdownMenu.Trigger class={buttonVariants({ variant: 'ghost', size: 'icon' })} {disabled} aria-label="More for {of}"><Ellipsis /></DropdownMenu.Trigger>
	<DropdownMenu.Content align="end" class="w-auto min-w-40">
		{#each acts as { name, go } (name)}
			<DropdownMenu.Item onSelect={() => void go()}>{name}</DropdownMenu.Item>
		{/each}
	</DropdownMenu.Content>
</DropdownMenu.Root>
