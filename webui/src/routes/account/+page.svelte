<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import Keys from '#lib/account/Keys.svelte';
	import Leave from '#lib/account/Leave.svelte';
	import { Overview } from '#lib/account/overview.svelte.js';
	import Profile from '#lib/account/Profile.svelte';
	import ResetNotice from '#lib/account/ResetNotice.svelte';
	import Security from '#lib/account/Security.svelte';
	import Timeline from '#lib/account/Timeline.svelte';
	import Where from '#lib/account/Where.svelte';
	import { errorText } from '#lib/api.js';
	import Head from '#lib/look/Head.svelte';
	import Looks from '#lib/look/Looks.svelte';
	import { session } from '#lib/session.svelte.js';

	const overview = new Overview();
	let profile = $state<Profile>();

	onMount(async () => {
		try {
			await Promise.all([overview.load(), overview.loadPhoto()]);
		} catch (err) {
			toast.error(errorText(err));
		}
	});
</script>

<svelte:head><title>Account · idp</title></svelte:head>

{#if session.me}
	<div class="account">
		<ResetNotice />
		<Head
			me={session.me}
			photo={overview.photo}
			factors={overview.factors}
			sessions={overview.sessions}
			visits={overview.visits}
			changePhoto={() => profile?.choosePhoto()}
		/>
		<Where {overview} name={session.me.name} />
		<div class="two">
			<div>
				<Security {overview} />
				<Keys />
				<Profile bind:this={profile} {overview} />
			</div>
			<Timeline entries={overview.entries} me={session.me.id} />
		</div>
		<Looks />
		<Leave />
	</div>
{/if}
