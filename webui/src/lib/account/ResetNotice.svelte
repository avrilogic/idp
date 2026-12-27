<script lang="ts">
	// Shown while an administrator's reset waits: whoever can still sign in may
	// stop it.
	import { toast } from 'svelte-sonner';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { errorText, me } from '#lib/api.js';
	import { when } from '#lib/format.js';
	import { session } from '#lib/session.svelte.js';
	import { confirm } from './confirm.svelte.js';

	let busy = $state(false);
	async function stop() {
		busy = true;
		try {
			await confirm.around(() => me.stopMyReset({}));
			toast.success('Your ways to sign in stay');
			await session.load();
		} catch (err) {
			toast.error(errorText(err));
		} finally {
			busy = false;
		}
	}
</script>

{#if session.me?.resetAt}
	<Alert.Root variant="destructive">
		<Alert.Title>Your ways to sign in will be removed</Alert.Title>
		<Alert.Description>
			<p>
				After {when(session.me.resetAt)}, your password, passkeys, app and recovery codes do not work any more. An administrator
				planned this because you lost them. If you did not, stop it.
			</p>
			<Button size="sm" variant="outline" disabled={busy} onclick={stop}>Keep them</Button>
		</Alert.Description>
	</Alert.Root>
{/if}
