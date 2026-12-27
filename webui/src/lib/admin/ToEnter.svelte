<script lang="ts">
	// What to enter in a program so that it finds idp (US3.2).
	import Copy from './Copy.svelte';

	let { id, secret }: { id: string; /** Shown once. */ secret?: string } = $props();

	const issuer = location.origin;
</script>

<dl class="divide-y">
	<Copy label="Issuer" value={issuer} />
	<Copy label="Client ID" value={id} />
	{#if secret}<Copy label="Client secret" value={secret} />{/if}
	<Copy label="Scopes" value="openid email profile groups" />
</dl>
<details class="text-sm">
	<summary class="cursor-pointer text-muted-foreground">If it does not find the rest by itself</summary>
	<dl class="mt-2 divide-y">
		<Copy label="Discovery" value="{issuer}/.well-known/openid-configuration" />
		<Copy label="Authorization" value="{issuer}/oauth/authorize" />
		<Copy label="Token" value="{issuer}/oauth/token" />
		<Copy label="User info" value="{issuer}/oauth/userinfo" />
		<Copy label="Keys" value="{issuer}/oauth/keys" />
		<Copy label="Sign out" value="{issuer}/oauth/logout" />
	</dl>
</details>
