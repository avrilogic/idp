<script lang="ts">
	// Shows what confirm.svelte.ts asks.
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { session } from '#lib/session.svelte.js';
	import ActForm from './ActForm.svelte';
	import { confirm } from './confirm.svelte.js';
	import SignInForm from './SignInForm.svelte';

	const act = $derived(confirm.asked?.act);
</script>

<!-- Made anew for each question: then it lies above a dialog that has asked it. -->
{#if confirm.asked}
	<Dialog.Root bind:open={() => true, (open) => !open && confirm.done(false)}>
		<Dialog.Content class="sm:max-w-sm">
			<Dialog.Header>
				<Dialog.Title>{act ? act.what || 'Confirm this' : 'Confirm that it is you'}</Dialog.Title>
				<Dialog.Description>
					{#if act}
						This is confirmed every time, for this one change. If you did not start it, close this window.
					{:else}
						This change matters, so being signed in is not enough. It lasts for 15 minutes.
					{/if}
				</Dialog.Description>
			</Dialog.Header>
			{#if act}
				<ActForm number={act.number} factors={confirm.asked.factors} done={() => confirm.done(true)} />
			{:else if session.me}
				<SignInForm known={{ email: session.me.email, factors: confirm.asked.factors }} done={() => confirm.done(true)} />
			{/if}
		</Dialog.Content>
	</Dialog.Root>
{/if}
