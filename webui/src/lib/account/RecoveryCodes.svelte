<script lang="ts">
	// New recovery codes, shown once.
	import { toast } from 'svelte-sonner';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';

	let { codes = $bindable() }: { codes: string[] } = $props();

	const shown = $derived(codes.map((c) => c.match(/.{1,4}/g)!.join('-')));
	const text = $derived(`Recovery codes for ${location.host}\n\n${shown.join('\n')}\n`);

	async function copy() {
		await navigator.clipboard.writeText(text);
		toast.success('Copied');
	}
	function save() {
		const link = document.createElement('a');
		link.href = URL.createObjectURL(new Blob([text], { type: 'text/plain' }));
		link.download = `recovery-codes-${location.hostname}.txt`;
		link.click();
		URL.revokeObjectURL(link.href);
	}
</script>

<!-- It closes only with the button: nobody shall lose them by a click beside it. -->
<Dialog.Root open={codes.length > 0}>
	<Dialog.Content class="sm:max-w-md" showCloseButton={false} escapeKeydownBehavior="ignore" interactOutsideBehavior="ignore">
		<Dialog.Header>
			<Dialog.Title>Your recovery codes</Dialog.Title>
			<Dialog.Description>
				Each opens your account once, together with the password, when your phone or passkey is gone. Print them or write them down:
				they are not shown again, and the codes you had before do not work any more.
			</Dialog.Description>
		</Dialog.Header>
		<ol class="grid gap-x-6 gap-y-1 rounded-md bg-muted p-4 font-mono text-sm sm:grid-cols-2">
			{#each shown as code (code)}<li>{code}</li>{/each}
		</ol>
		<Dialog.Footer>
			<Button variant="outline" onclick={copy}>Copy</Button>
			<Button variant="outline" onclick={save}>Save as a file</Button>
			<Button onclick={() => (codes = [])}>I have them</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
