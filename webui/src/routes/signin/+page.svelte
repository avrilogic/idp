<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { arrive } from '#lib/account/arrive.js';
	import { waitingProgram, waits } from '#lib/account/goal.js';
	import SignInForm from '#lib/account/SignInForm.svelte';
	import Door from '#lib/look/Door.svelte';

	let tenant = $state('');
	let openSignUp = $state(false);
	let goal = $state(waits(page.url.search));
	// The form does not wait for it.
	onMount(async () => (goal = await waitingProgram(page.url.search)));
</script>

<Door title="Sign in" moment="signin" {goal} {tenant}>
	<SignInForm bind:tenant bind:openSignUp to={goal?.name} hint={goal?.email} done={() => arrive()} />
	<p class="door-foot">
		{#if openSignUp}<a href="/join{page.url.search}">Open an account</a>{/if}
		<a class="quiet" href="/recover{page.url.search}">Cannot sign in?</a>
	</p>
</Door>
