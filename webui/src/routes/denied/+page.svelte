<script lang="ts">
	import { page } from '$app/state';
	import { waitingRequest } from '#lib/account/next.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import Door from '#lib/look/Door.svelte';

	const request = $derived(waitingRequest(page.url.searchParams.get('next'), page.url.origin));
</script>

<Door title="Not for this account" text="Your account may not use this program. An administrator can change that.">
	{#if request}
		<!-- The service answers this address, not this app. -->
		<Button href="{request}&refuse=yes" data-sveltekit-reload>Back to the program</Button>
		<Button href="/signin?next={encodeURIComponent(request)}" variant="outline">Use another account</Button>
	{/if}
</Door>
