<script lang="ts">
	// One outpost: how it is, and the hosts that it guards.
	import DoorClosedLocked from '@lucide/svelte/icons/door-closed-locked';
	import { toast } from 'svelte-sonner';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { errorText, outpost, people, program } from '#lib/api.js';
	import { count, whoMay } from '#lib/admin/access.js';
	import HostDialog, { type Editing } from '#lib/admin/HostDialog.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import OutpostLine from '#lib/admin/OutpostLine.svelte';
	import { fromGuarding, noHost, ownHeaders, stateOf, toGuarding } from '#lib/admin/outposts.js';
	import Page from '#lib/admin/Page.svelte';
	import type { HostForm } from '#lib/admin/schema.js';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { when } from '#lib/format.js';
	import type { GuardedHost } from '#lib/gen/idp/v1/outpost_pb.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';

	const id = page.params.id!;
	const loaded = new Loaded(async () => {
		const [{ outposts }, { programs }, { groups }] = await Promise.all([outpost.listOutposts({}), program.listPrograms({}), people.listGroups({})]);
		const it = outposts.find((o) => o.id === id);
		if (!it) throw new Error('This outpost does not exist any more.');
		return { it, programs: new Map(programs.map((p) => [p.id, p])), groups: new Map(groups.map((g) => [g.id, g.name])) };
	});
	const name = () => loaded.value!.it.name;

	let editing = $state<Editing | null>(null);
	let question = $state<Question | null>(null);
	let line = $state('');

	function save(programId: string | undefined, values: HostForm) {
		const guarding = toGuarding(values);
		if (programId) {
			const change = { outpostId: id, version: loaded.value!.it.version, programId, guarding };
			return loaded.save((how) => outpost.changeHost(change, how), 'Saved how it is guarded', `Change how ${values.name} is guarded`);
		}
		const { name: called, host } = values;
		const said = `${called} is guarded. Now say who may use it.`;
		return loaded.save<unknown>((how) => outpost.addHost({ outpostId: id, name: called, host, guarding }, how), said, `Let ${name()} guard ${host}`);
	}
	const change = (h: GuardedHost) => (editing = { program: h.programId, values: { ...noHost, name: h.name, host: h.host, ...fromGuarding(h.guarding!) } });
	const letGo = (h: GuardedHost) =>
		(question = {
			title: `Stop guarding ${h.name}?`,
			text: 'Everybody is signed out there, and the program here goes. As long as the reverse proxy asks the outpost, nobody gets in any more.',
			button: 'Stop guarding it',
			go: () => loaded.act(() => outpost.removeHost({ outpostId: id, programId: h.programId }), `${h.name} is not guarded any more`)
		});
	const remove = () =>
		(question = {
			title: `Remove the outpost ${name()}?`,
			text: 'It guards nothing any more, and nobody gets into its hosts as long as the reverse proxy asks it. Their programs here go, too.',
			button: 'Remove',
			go: async () => {
				const removed = await loaded.act(() => outpost.removeOutpost({ id }).then(() => goto('/admin/outposts')), 'Outpost removed');
				if (removed) loaded.value = null;
			}
		});
	async function anew() {
		try {
			({ line } = await confirm.around((how) => outpost.newLine({ id }, how), `Make a new line for ${name()}`));
		} catch (err) {
			toast.error(errorText(err));
		}
	}
	async function joined() {
		line = '';
		toast.success(`${name()} has joined`);
		await loaded.load();
	}
</script>

{#snippet row(label: string, value: string, more = '')}
	<div class="py-1.5 sm:flex sm:gap-3">
		<dt class="shrink-0 text-sm text-muted-foreground sm:w-28">{label}</dt>
		<dd class="min-w-0 text-sm break-words">{value}{#if more}<small class="block text-muted-foreground">{more}</small>{/if}</dd>
	</div>
{/snippet}

<Page title={loaded.value?.it.name ?? 'Outpost'} text={(v) => stateOf(v.it).text} {loaded} back={{ href: '/admin/outposts', text: 'Outposts' }}>
	{#snippet sign()}<span class="row-icon group-sign"><DoorClosedLocked /></span>{/snippet}
	{#snippet children({ it, programs, groups })}
		<Section id="hosts" title={count(it.hosts.length, 'host', 'hosts')} text="What the outpost guards. Each is a program, and you say there who may use it.">
			{#snippet acts()}
				{#if it.joinedAt}<Button size="sm" disabled={loaded.busy} onclick={() => (editing = { values: noHost })}>Guard a host</Button>{/if}
			{/snippet}
			{#if it.hosts.length}
				<ul class="rows">
					{#each it.hosts as h (h.programId)}
						{@const p = programs.get(h.programId)}
						{@const g = h.guarding!}
						<li class="with-more">
							<Tile program={{ id: h.programId, name: h.name, icon: p?.settings?.icon ?? '' }} size={42} />
							<div>
								<b><a href="/admin/programs/{h.programId}">{h.name}</a></b>
								<small class="font-mono break-all">{h.host}</small>
								{#if g.freePaths.length}<small class="todo-text">Open to everybody: <span class="font-mono break-all">{g.freePaths.join(', ')}</span></small>{/if}
								{#if ownHeaders(g).length}<small>Also tells the app in <span class="font-mono break-all">{ownHeaders(g).join(', ')}</span></small>{/if}
								{#if g.sensitive}<small>Closes 15 minutes after idp is away</small>{/if}
							</div>
							<div class="chips">
								{#each whoMay(p?.access, groups) as who (who)}<span class="chip">{who}</span>{:else}<span class="aside">Nobody may use it yet</span>{/each}
							</div>
							<div class="row-acts">
								<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} aria-label="Change how {h.name} is guarded" onclick={() => change(h)}>Change</Button>
								<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} aria-label="Stop guarding {h.name}" onclick={() => letGo(h)}>Remove</Button>
							</div>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="quiet">{it.joinedAt ? 'None yet.' : 'It can guard something once it has joined.'}</p>
			{/if}
		</Section>
		<Section id="joined" title={it.joinedAt ? 'How it is connected' : 'It has not joined yet'} text={it.joinedAt ? 'With a key that it made itself and that nobody has seen.' : 'It needs a line for that.'}>
			<div class="grid max-w-2xl gap-4">
				{#if it.joinedAt}
					<dl class="divide-y">
						{@render row('Joined', when(it.joinedAt))}
						{#if it.askedAt}{@render row('Asked last', when(it.askedAt), 'It asks all the time what is new.')}{/if}
						{#if it.softwareVersion}{@render row('Version', it.softwareVersion, 'As it says itself.')}{/if}
					</dl>
				{/if}
				{#if line}
					<OutpostLine {id} {line} {joined} />
				{:else}
					{#if it.joinedAt}<p class="text-sm">Set up anew, or on another machine? Whoever uses a new line takes its place, and what was there before is out.</p>{/if}
					<Button class="justify-self-start" variant={it.joinedAt ? 'outline' : 'default'} size="sm" onclick={anew}>Make a new line</Button>
				{/if}
			</div>
		</Section>
		<div class="account-end">
			<p>Not needed any more? Nobody gets into its hosts then, as long as the reverse proxy asks it.</p>
			<Button variant="destructive" size="sm" disabled={loaded.busy} onclick={remove}>Remove this outpost</Button>
		</div>
	{/snippet}
</Page>

<HostDialog bind:host={editing} {save} />
<Ask bind:question />
