<script lang="ts">
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { errorText, log } from '#lib/api.js';
	import type { Entry } from '#lib/gen/idp/v1/log_pb.js';
	import Entries from '#lib/log/Entries.svelte';
	import Section from '#lib/look/Section.svelte';
	import { session } from '#lib/session.svelte.js';

	let entries = $state.raw<Entry[]>([]);
	let more = $state(false);
	let busy = $state(true);

	async function older() {
		busy = true;
		try {
			const found = await log.listOwnEntries({ before: entries.at(-1)?.number });
			entries = [...entries, ...found.entries];
			more = found.more;
		} catch (err) {
			toast.error(errorText(err));
		} finally {
			busy = false;
		}
	}
	onMount(older);
</script>

<svelte:head><title>What happened · Account</title></svelte:head>

<div class="account">
	<div class="page-head">
		<a href="/account" class="page-back"><ArrowLeft size={16} />Account</a>
		<div class="page-title">
			<h1>What happened</h1>
			<p>With your account, and what you did. If you do not know something, change your password.</p>
		</div>
	</div>
	{#if entries.length || !busy}
		<Section id="entries" title="Entries"><Entries {entries} {more} {busy} me={session.me?.id} {older} /></Section>
	{/if}
</div>
