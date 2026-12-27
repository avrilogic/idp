<script lang="ts">
	import { useSearchParams } from 'runed/kit';
	import * as v from 'valibot';
	import { log, people } from '#lib/api.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { Entry } from '#lib/gen/idp/v1/log_pb.js';
	import Entries from '#lib/log/Entries.svelte';
	import Section from '#lib/look/Section.svelte';

	const text = v.optional(v.fallback(v.string(), ''), '');
	const params = useSearchParams(v.object({ person: text, about: text }), { pushHistory: false, noScroll: true });
	const kinds = [
		['', 'Everything'],
		['session.', 'Signing in and out'],
		['account.', 'Accounts'],
		['client.', 'Programs'],
		['group.', 'Groups'],
		['invitation.', 'Invitations'],
		['tenant.', 'Settings']
	] as const;

	const found = (before?: bigint) =>
		log.listEntries({ accountId: params.person, action: params.about, before });
	const loaded = new Loaded(async () => {
		const [{ entries, more }, { groups }, person] = await Promise.all([
			found(),
			people.listGroups({}),
			// Whoever is gone still has entries.
			params.person ? people.getPerson({ id: params.person }).catch(() => null) : null
		]);
		return { entries, more, names: new Map(groups.map((g) => [g.id, g.name])), person: person?.person?.name };
	});
	let busy = $state(false);
	async function older(entries: Entry[]) {
		busy = true;
		try {
			const next = await found(entries.at(-1)?.number);
			loaded.value = { ...loaded.value!, entries: [...entries, ...next.entries], more: next.more };
		} finally {
			busy = false;
		}
	}
	function show(what: { about?: string; person?: string }) {
		Object.assign(params, what);
		loaded.load();
	}
</script>

<Page title="Log" text="What happened here, and who did it. Nobody can change it." {loaded}>
	{#snippet children(value)}
		<Section id="entries" title={kinds.find(([action]) => action === params.about)?.[1] ?? 'Entries'}>
			<div class="pills" role="group" aria-label="What to show">
				{#each kinds as [action, name] (action)}
					<button type="button" aria-pressed={params.about === action} onclick={() => show({ about: action })}>{name}</button>
				{/each}
			</div>
			{#if params.person}
				<p class="pt-4">
					Only {value.person ?? 'one account'}
					<Button variant="link" size="sm" class="px-1" onclick={() => show({ person: '' })}>Show all</Button>
				</p>
			{/if}
			<Entries entries={value.entries} more={value.more} names={value.names} {busy} older={() => older(value.entries)} />
		</Section>
	{/snippet}
</Page>
