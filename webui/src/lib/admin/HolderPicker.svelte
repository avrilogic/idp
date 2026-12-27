<script lang="ts">
	// Chooses who gets a role: everybody, a group, or one person. With `single`
	// only people. The choice is one text, so that it fits into an address.
	import Globe from '@lucide/svelte/icons/globe';
	import UsersRound from '@lucide/svelte/icons/users-round';
	import X from '@lucide/svelte/icons/x';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { people } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import Person from '#lib/look/Person.svelte';
	import { ALL, group, person, read } from './holder.js';

	interface One {
		id: string;
		name: string;
		email: string;
	}
	let {
		value = $bindable(),
		groups = [],
		known = [],
		single = false,
		disabled = false,
		...rest
	}: {
		value: string;
		groups?: { id: string; name: string }[];
		/** Who may be chosen already. */
		known?: { id: string; name: string }[];
		single?: boolean;
		disabled?: boolean;
		id?: string;
		'aria-invalid'?: true;
		'aria-describedby'?: string;
	} = $props();

	let search = $state('');
	let found = $state.raw<One[]>([]);
	let picked = $state.raw<One | null>(null);

	const chosen = $derived(read(value));
	const name = $derived(
		chosen.kind === 'all'
			? 'Everybody'
			: chosen.kind === 'group'
				? (groups.find((g) => g.id === chosen.id)?.name ?? 'A group')
				: ([picked, ...known].find((p) => p?.id === chosen.id)?.name ?? 'Somebody')
	);
	const fits = $derived(groups.filter((g) => g.name.toLowerCase().includes(search.trim().toLowerCase())).slice(0, 8));

	let waiting: ReturnType<typeof setTimeout>;
	let turn = 0;
	function searched(text: string) {
		search = text;
		clearTimeout(waiting);
		const mine = ++turn;
		if (!text.trim()) return (found = []);
		waiting = setTimeout(async () => {
			const answer = await confirm.around(() => people.listPeople({ search: text })).catch(() => ({ people: [] }));
			if (mine === turn) found = answer.people.slice(0, 6);
		}, 200);
	}
	function choose(next: string, one: One | null = null) {
		picked = one;
		value = next;
		searched('');
	}
</script>

{#snippet option(text: string, note: string, go: () => void)}
	<li>
		<Button variant="ghost" size="sm" class="h-auto w-full justify-start py-1.5 text-left" {disabled} onclick={go}>
			<span class="min-w-0"><span class="block break-words whitespace-normal">{text}</span><span class="block text-xs font-normal break-all whitespace-normal text-muted-foreground">{note}</span></span>
		</Button>
	</li>
{/snippet}

{#if chosen.kind !== 'none'}
	<div class="picked" id={rest.id}>
		{#if chosen.kind === 'person'}<Person {name} size={34} />{:else}<span class="row-icon">{#if chosen.kind === 'all'}<Globe />{:else}<UsersRound />{/if}</span>{/if}
		<b>{name}</b>
		<Button variant="ghost" size="icon-sm" {disabled} aria-label="Choose somebody else than {name}" onclick={() => choose('')}><X /></Button>
	</div>
{:else}
	<div class="grid gap-1">
		<Input type="search" placeholder={single ? 'Name, username or e-mail' : 'A group, or somebody by name or e-mail'} {disabled} {...rest} bind:value={() => search, searched} />
		{#if (!single && !search) || fits.length || found.length}
			<ul class="rounded-md border p-1" aria-label="To choose from">
				{#if !single && !search}{@render option('Everybody', 'with an account here', () => choose(ALL))}{/if}
				{#if !single}{#each fits as g (g.id)}{@render option(g.name, 'a group', () => choose(group(g.id)))}{/each}{/if}
				{#each found as p (p.id)}{@render option(p.name, p.email, () => choose(person(p.id), p))}{/each}
			</ul>
		{/if}
	</div>
{/if}
