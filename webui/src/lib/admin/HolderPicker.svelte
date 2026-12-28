<script lang="ts">
	// Chooses who gets a role: everybody, a group, one person, or a program for
	// itself. With `single` no everybody and no groups. The choice is one text, so
	// that it fits into an address.
	import Globe from '@lucide/svelte/icons/globe';
	import UsersRound from '@lucide/svelte/icons/users-round';
	import X from '@lucide/svelte/icons/x';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { people } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import Person from '#lib/look/Person.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import { ALL, group, person, program, read } from './holder.js';

	interface One {
		id: string;
		name: string;
		email: string;
	}
	let {
		value = $bindable(),
		groups = [],
		programs = [],
		known = [],
		single = false,
		disabled = false,
		...rest
	}: {
		value: string;
		groups?: { id: string; name: string }[];
		/** `not`: why it cannot be chosen. */
		programs?: { id: string; name: string; icon: string; not?: string }[];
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
				: chosen.kind === 'program'
					? (programs.find((p) => p.id === chosen.id)?.name ?? chosen.id)
					: ([picked, ...known].find((p) => p?.id === chosen.id)?.name ?? 'Somebody')
	);
	const fitting = <T extends { name: string }>(all: T[]) => all.filter((one) => one.name.toLowerCase().includes(search.trim().toLowerCase())).slice(0, 8);
	const fits = $derived(fitting(groups));
	/** Those that can be chosen first. */
	const able = $derived(fitting([...programs].sort((a, b) => Number(!!a.not) - Number(!!b.not))));
	const hint = $derived(
		single
			? programs.length
				? 'Somebody by name or e-mail, or a program'
				: 'Name, username or e-mail'
			: programs.length
				? 'A group, a program, or somebody by name or e-mail'
				: 'A group, or somebody by name or e-mail'
	);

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

{#snippet option(text: string, note: string, go: () => void, not = false)}
	<li>
		<Button variant="ghost" size="sm" class="h-auto w-full justify-start py-1.5 text-left" disabled={disabled || not} onclick={go}>
			<span class="min-w-0"><span class="block break-words whitespace-normal">{text}</span><span class="block text-xs font-normal break-all whitespace-normal text-muted-foreground">{note}</span></span>
		</Button>
	</li>
{/snippet}

{#if chosen.kind !== 'none'}
	<div class="picked" id={rest.id}>
		{#if chosen.kind === 'person'}<Person {name} size={34} />{:else if chosen.kind === 'program'}<Tile program={{ id: chosen.id, name, icon: programs.find((p) => p.id === chosen.id)?.icon ?? '' }} size={34} />{:else}<span class="row-icon">{#if chosen.kind === 'all'}<Globe />{:else}<UsersRound />{/if}</span>{/if}
		<b>{name}</b>
		<Button variant="ghost" size="icon-sm" {disabled} aria-label="Choose somebody else than {name}" onclick={() => choose('')}><X /></Button>
	</div>
{:else}
	<div class="grid gap-1">
		<Input type="search" placeholder={hint} {disabled} {...rest} bind:value={() => search, searched} />
		{#if (!single && !search) || fits.length || able.length || found.length}
			<ul class="rounded-md border p-1" aria-label="To choose from">
				{#if !single && !search}{@render option('Everybody', 'with an account here', () => choose(ALL))}{/if}
				{#if !single}{#each fits as g (g.id)}{@render option(g.name, 'a group', () => choose(group(g.id)))}{/each}{/if}
				{#each able as p (p.id)}{@render option(p.name, p.not ?? 'a program, for what it does by itself', () => choose(program(p.id)), !!p.not)}{/each}
				{#each found as p (p.id)}{@render option(p.name, p.email, () => choose(person(p.id), p))}{/each}
			</ul>
		{/if}
	</div>
{/if}
