<script lang="ts">
	// A new key, shown once.
	import { toast } from 'svelte-sonner';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';

	let { key, name, done }: { /** Empty: nothing to show. */ key: string; name: string; done: () => unknown } = $props();

	async function copy() {
		await navigator.clipboard.writeText(key);
		toast.success('Copied');
	}
</script>

<!-- It closes only with the button: nobody shall lose it by a click beside it. -->
<Dialog.Root open={!!key}>
	<Dialog.Content class="sm:max-w-md" showCloseButton={false} escapeKeydownBehavior="ignore" interactOutsideBehavior="ignore">
		<Dialog.Header>
			<Dialog.Title>The key “{name}”</Dialog.Title>
			<Dialog.Description>
				It is shown only now. Put it where the agent or script keeps its secrets, and nowhere else: whoever has it can do what it may do.
			</Dialog.Description>
		</Dialog.Header>
		<code class="rounded-md bg-muted p-4 font-mono text-sm break-all select-all">{key}</code>
		<p class="text-sm text-muted-foreground">A program gets it with every request, as <code class="break-words">Authorization: Bearer</code> and the key.</p>
		<Dialog.Footer>
			<Button variant="outline" onclick={copy}>Copy</Button>
			<Button onclick={done}>I have it</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
