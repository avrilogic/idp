<script lang="ts">
	// What somebody can do, by how much it matters.
	import UserRoundCheck from '@lucide/svelte/icons/user-round-check';
	import UserRound from '@lucide/svelte/icons/user-round';
	import type { Action } from '#lib/gen/idp/v1/rights_pb.js';
	import { levels } from './effect.js';
	import { signedIn } from './rule.js';

	let { actions }: { actions: Action[] } = $props();
</script>

<dl class="can">
	{#each levels as [level, name] (level)}
		{@const all = actions.filter((a) => a.level === level)}
		{#if all.length}
			<dt>{name}</dt>
			<dd class="chips">
				{#each all as a (a.name)}
					<span class={['chip', a.gone && 'gone']} title={a.gone ? `${a.name}: gone from the program, still there for older versions of it` : a.help || a.name}>
						{a.title}{#if a.personOnly}<UserRound size={13} aria-label="(only in person)" />{/if}{#if a.proof}<UserRoundCheck size={13} aria-label="(only {signedIn(a.proof)})" />{/if}
					</span>
				{/each}
			</dd>
		{/if}
	{/each}
</dl>
{#if actions.some((a) => a.personOnly)}
	<p class="can-note"><UserRound size={14} aria-hidden="true" />Only in person, never by a key, an agent or a program.</p>
{/if}
{#if actions.some((a) => a.proof)}
	<p class="can-note"><UserRoundCheck size={14} aria-hidden="true" />The program asks once more who it is, right before.</p>
{/if}
