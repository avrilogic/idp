<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { goto } from '$app/navigation';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { errorText, me } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';
	import { confirm } from './confirm.svelte.js';

	let question = $state<Question | null>(null);

	async function leave() {
		try {
			await confirm.around(() => me.leave({}));
			await goto('/signin');
			session.me = null;
		} catch (err) {
			toast.error(errorText(err));
		}
	}
	const ask = () =>
		(question = {
			title: 'Remove your account?',
			text: 'You are signed out everywhere, also in programs. For 30 days an administrator can bring the account back; then it is gone for good. What programs have stored about you, they keep until you ask them.',
			button: 'Remove my account',
			go: leave
		});
</script>

<footer class="account-end">
	<span>Something here you do not know? Change your password, that signs out everybody else. Keys and agents go on: end those you do not know.</span>
	{#if !session.me?.admin}<Button variant="ghost" size="sm" class="text-destructive hover:text-destructive" onclick={ask}>Remove my account</Button>{/if}
</footer>
<Ask bind:question />
