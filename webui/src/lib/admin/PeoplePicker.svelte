<script lang="ts">
	// Chooses single people: those chosen, and a search for others.
	import X from '@lucide/svelte/icons/x';
	import { people } from '#lib/api.js';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';

	interface One {
		id: string;
		name: string;
		email: string;
	}
	let {
		chosen = $bindable(),
		known,
		disabled = false
	}: { chosen: string[]; /** Names of those chosen already. */ known: One[]; disabled?: boolean } = $props();

	let search = $state('');
	let found = $state.raw<One[]>([]);
	let added = $state.raw<One[]>([]);
	const names = $derived(new Map([...known, ...added].map((p) => [p.id, p])));

	let waiting: ReturnType<typeof setTimeout>;
	let turn = 0;
	function searched(text: string) {
		search = text;
		clearTimeout(waiting);
		const mine = ++turn;
		if (!text.trim()) return (found = []);
		waiting = setTimeout(async () => {
			const answer = await confirm.around(() => people.listPeople({ search: text })).catch(() => ({ people: [] }));
			if (mine === turn) found = answer.people.filter((p) => !chosen.includes(p.id)).slice(0, 6);
		}, 200);
	}
	function add(p: One) {
		added = [...added, p];
		chosen = [...chosen, p.id];
		searched('');
	}
</script>

{#if chosen.length}
	<ul class="flex flex-wrap gap-2" aria-label="People chosen">
		{#each chosen as id (id)}
			{@const name = names.get(id)?.name ?? 'Somebody'}
			<li class="flex items-center gap-1 rounded-md border bg-muted/50 py-0.5 pr-0.5 pl-2 text-sm">
				{name}
				<Button
					variant="ghost"
					size="icon-xs"
					{disabled}
					aria-label="Take out {name}"
					onclick={() => (chosen = chosen.filter((c) => c !== id))}><X /></Button
				>
			</li>
		{/each}
	</ul>
{/if}
<div class="grid max-w-sm gap-1">
	<Input type="search" placeholder="Add somebody by name or e-mail" aria-label="Add somebody" {disabled} bind:value={() => search, searched} />
	{#if found.length}
		<ul class="rounded-md border p-1">
			{#each found as p (p.id)}
				<li>
					<Button variant="ghost" size="sm" class="h-auto w-full justify-start py-1.5 text-left" onclick={() => add(p)}>
						<span class="min-w-0"
							><span class="block truncate">{p.name}</span><span class="block truncate text-xs font-normal text-muted-foreground"
								>{p.email}</span
							></span
						>
					</Button>
				</li>
			{/each}
		</ul>
	{/if}
</div>
