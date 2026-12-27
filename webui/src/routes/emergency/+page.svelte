<script lang="ts">
	// A link that somebody made on the machine (`idp emergency sign-in`) signs an
	// administrator in. The token is behind the #, which is sent nowhere.
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { Button } from '#lib/components/ui/button/index.js';
	import { errorText, signIn } from '#lib/api.js';
	import Door from '#lib/look/Door.svelte';
	import { session } from '#lib/session.svelte.js';

	let token = $state('');
	let error = $state('');
	let busy = $state(false);

	onMount(() => {
		token = location.hash.slice(1);
		if (!token) error = 'This link is not complete. Copy all of it.';
	});

	async function enter() {
		[busy, error] = [true, ''];
		try {
			const { attempt } = await signIn.beginAttempt({});
			await signIn.tryEmergencyLink({ attempt, token });
			session.me = null; // it may have been somebody else's
			await goto('/account');
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}
</script>

<Door title="Emergency sign-in" text="This link was made on the machine. It works once." {error}>
	<p class="text-sm">
		You can then add a passkey or an app, and remove what you have lost. Administration opens after you have signed in
		with the new one.
	</p>
	<Button disabled={busy || !token} onclick={enter}>Sign in</Button>
</Door>
