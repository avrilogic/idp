<script lang="ts">
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import Mail from '@lucide/svelte/icons/mail';
	import { useSearchParams } from 'runed/kit';
	import * as v from 'valibot';
	import Row from '#lib/account/Row.svelte';
	import { people } from '#lib/api.js';
	import { count } from '#lib/admin/access.js';
	import InviteDialog from '#lib/admin/InviteDialog.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { short, when } from '#lib/format.js';
	import Person from '#lib/look/Person.svelte';
	import Section from '#lib/look/Section.svelte';

	const params = useSearchParams(v.object({ search: v.optional(v.fallback(v.string(), ''), '') }), {
		pushHistory: false,
		noScroll: true
	});
	const loaded = new Loaded(async () => {
		const search = params.search;
		const [found, { groups }, { invitations }] = await Promise.all([
			people.listPeople({ search }),
			people.listGroups({}),
			people.listInvitations({})
		]);
		const names = new Map(groups.map((g) => [g.id, g.name]));
		const named = (ids: string[]) => ids.flatMap((id) => names.get(id) ?? []);
		return { ...found, search, groups, named, invitations };
	});

	let inviting = $state(false);
	const invite = (email: string, groupIds: string[], seen: bigint) =>
		loaded.save((how) => people.invite({ email, groupIds, seen }, how), `The invitation is on its way to ${email}`, `Invite ${email}`);

	let waiting: ReturnType<typeof setTimeout>;
	function searched(search: string) {
		params.search = search;
		clearTimeout(waiting);
		waiting = setTimeout(loaded.load, 200);
	}
	const title = ({ people, more, search }: { people: unknown[]; more: boolean; search: string }) =>
		more ? `The first ${people.length}` : search ? `${people.length} found` : count(people.length, 'account', 'accounts');
</script>

<Page title="People" text="Everybody with an account here." {loaded}>
	{#snippet actions()}
		<Button disabled={!loaded.value} onclick={() => (inviting = true)}>Invite</Button>
	{/snippet}
	{#snippet children(value)}
		<Section id="accounts" title={title(value)} text={value.more ? 'Search for the others.' : undefined}>
			{#snippet acts()}
				<Input
					type="search"
					class="w-full sm:w-64"
					placeholder="Name, username or e-mail"
					aria-label="Search people"
					bind:value={() => params.search, searched}
				/>
			{/snippet}
			{#if value.people.length}
				<ul class="rows">
					{#each value.people as p (p.id)}
						<li class="goes with-more">
							<Person name={p.name} size={42} />
							<div>
								<b>
									<a href="/admin/people/{p.id}">{p.name}</a>
									{#if p.admin}<Badge>Administrator</Badge>{/if}
									{#if p.suspended}<Badge variant="destructive">Suspended</Badge>{/if}
									{#if p.leaving}<Badge variant="destructive">Removed</Badge>{/if}
									{#if !p.protected}<Badge variant="secondary">Password only</Badge>{/if}
								</b>
								<small>{p.email}{p.username && ` · ${p.username}`}</small>
							</div>
							<div class="chips">{#each value.named(p.groupIds) as name (name)}<span class="chip">{name}</span>{/each}</div>
							<span class="aside" title={when(p.seenAt)}>{p.seenAt ? `Here last: ${short(timestampDate(p.seenAt))}` : 'Not signed in'}</span>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="quiet py-4">Nobody found for “{value.search}”.</p>
			{/if}
		</Section>

		{#if value.invitations.length}
			<Section id="invitations" title="Open invitations" text="A link by mail to open an account, good for two weeks.">
				<ul class="rows">
					{#each value.invitations as i (i.id)}
						<Row icon={Mail} title={i.email} text={[`until ${when(i.expiresAt)}`, ...value.named(i.groupIds)].join(' · ')}>
							{#snippet acts()}
								<Button
									variant="ghost"
									size="sm"
									class="act"
									disabled={loaded.busy}
									onclick={() => loaded.act((how) => people.invite({ email: i.email, groupIds: i.groupIds }, how), 'A new link is on its way; the old one does not work any more', `Invite ${i.email} again`)}
								>
									Send again
								</Button>
								<Button
									variant="ghost"
									size="sm"
									class="act"
									disabled={loaded.busy}
									onclick={() => loaded.act(() => people.withdrawInvitation({ id: i.id }), 'Invitation withdrawn')}>Withdraw</Button
								>
							{/snippet}
						</Row>
					{/each}
				</ul>
			</Section>
		{/if}
	{/snippet}
</Page>

<InviteDialog bind:open={inviting} groups={loaded.value?.groups ?? []} send={invite} />
