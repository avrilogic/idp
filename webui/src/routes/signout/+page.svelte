<script lang="ts">
	import { page } from '$app/state';
	import { Button } from '#lib/components/ui/button/index.js';
	import Door from '#lib/look/Door.svelte';

	const done = $derived(page.url.searchParams.get('done') === 'yes');
	const notBack = $derived(page.url.searchParams.get('back') === 'no');
	// What the program said; the service checks it again.
	const known = ['id_token_hint', 'client_id', 'post_logout_redirect_uri', 'state'];
	const said = $derived([...page.url.searchParams].filter(([name]) => known.includes(name)));
</script>

{#if done}
	<Door title="Signed out" text="You are signed out here. A program that is still open may keep you signed in; sign out there too.">
		{#if notBack}
			<p class="text-muted-foreground text-sm">The program wanted to send you on, but the address could not be checked. You stay here.</p>
		{/if}
		<Button href="/signin" variant="outline">Sign in</Button>
	</Door>
{:else}
	<Door title="Sign out?" text="A program asks to sign you out here. The next program you open will ask you to sign in again.">
		<form class="grid" method="POST" action="/oauth/logout">
			{#each said as [name, value], i (i)}
				<input type="hidden" {name} {value} />
			{/each}
			<input type="hidden" name="confirm" value="yes" />
			<Button type="submit">Sign out</Button>
		</form>
		<Button href="/" variant="outline">Stay signed in</Button>
	</Door>
{/if}
