<script lang="ts">
	// One value to take over into a program.
	import CopyIcon from '@lucide/svelte/icons/copy';
	import { toast } from 'svelte-sonner';
	import { Button } from '#lib/components/ui/button/index.js';

	let { label, value }: { label: string; value: string } = $props();

	async function copy() {
		await navigator.clipboard.writeText(value);
		toast.success('Copied');
	}
</script>

<div class="flex items-center gap-2 py-1.5">
	<div class="min-w-0 grow sm:flex sm:gap-3">
		<dt class="shrink-0 text-sm text-muted-foreground sm:w-28">{label}</dt>
		<dd class="font-mono text-sm break-all">{value}</dd>
	</div>
	<Button variant="ghost" size="icon-sm" aria-label="Copy: {label}" onclick={copy}><CopyIcon /></Button>
</div>
