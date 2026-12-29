<script lang="ts" module>
	import type { Component } from 'svelte';
	import type { MailWay as Mail } from '#lib/gen/idp/v1/ways_pb.js';

	/** One kind of news, as idp and programs have it. */
	export interface Line {
		id: string;
		icon?: Component;
		name: string;
		text: string;
		listed: boolean;
		mail: Mail;
		mails: Mail[];
	}
	export interface Part {
		id: string;
		title: string;
		lines: Line[];
	}
</script>

<script lang="ts">
	// How the news of one place come: how much by mail, each kind, and what always
	// comes. idp and every program look the same here.
	import Bell from '@lucide/svelte/icons/bell';
	import Check from '@lucide/svelte/icons/check';
	import type { Snippet } from 'svelte';
	import Choose from '#lib/components/Choose.svelte';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import type { WaysPreset } from '#lib/gen/idp/v1/ways_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { mailWays, presets } from './kinds.js';

	let {
		of,
		place,
		preset,
		parts,
		always,
		alwaysText,
		disabled,
		choosePreset,
		choose,
		below
	}: {
		/** Begins the ids, so that there are no two of one. */
		of: string;
		/** Where the list is, in words. */
		place: string;
		preset: WaysPreset;
		parts: Part[];
		always: string[];
		alwaysText?: string;
		disabled: boolean;
		choosePreset: (preset: WaysPreset) => unknown;
		choose: (id: string, change: Partial<Pick<Line, 'listed' | 'mail'>>) => unknown;
		/** Below the choice of a mail. */
		below?: Snippet<[Line]>;
	} = $props();
</script>

<Section id="{of}-how-much" title="How much by mail">
	<RadioGroup.Root
		class="ways-presets"
		aria-labelledby="{of}-how-much-title"
		{disabled}
		bind:value={() => String(preset), (id) => void (Number(id) !== preset && choosePreset(Number(id)))}
	>
		{#each presets(place) as p (p.id)}
			<label class="ways-preset">
				<RadioGroup.Item value={String(p.id)} />
				<span><b>{p.name}</b><small>{p.text}</small></span>
			</label>
		{/each}
	</RadioGroup.Root>
</Section>

{#each parts as part (part.id)}
	<Section id="{of}-{part.id}" title={part.title}>
		<div class="ways" role="group" aria-labelledby="{of}-{part.id}-title">
			<div class="ways-head" aria-hidden="true"><span></span><span>{of === 'idp' ? 'In idp' : 'In app'}</span><span>By mail</span></div>
			<ul>
				{#each part.lines as line (line.id)}
					{@const Icon = line.icon ?? Bell}
					<li>
						<span class="row-icon"><Icon /></span>
						<div><b>{line.name}</b>{#if line.text}<small>{line.text}</small>{/if}</div>
						<label class="ways-switch">
							<span>In {place}</span>
							<Switch aria-label="{line.name}, in {place}" {disabled} bind:checked={() => line.listed, (listed) => void choose(line.id, { listed })} />
						</label>
						<div class="ways-mail">
							<Choose
								class="w-full"
								aria-label="{line.name}, by mail"
								options={line.mails.map((m) => [String(m), mailWays[m]] as const)}
								{disabled}
								bind:value={() => String(line.mail), (mail) => void (Number(mail) !== line.mail && choose(line.id, { mail: Number(mail) }))}
							/>
							{@render below?.(line)}
						</div>
					</li>
				{/each}
			</ul>
		</div>
	</Section>
{/each}
<p class="quiet text-sm">“Once a day” is one mail in the morning with everything since the last one. It does not come if nothing happened.</p>

{#if always.length}
	<Section id="{of}-always" title="Always by mail, at once" text={alwaysText}>
		<ul class="ways-always">
			{#each always as what (what)}<li><Check strokeWidth={2.5} />{what}</li>{/each}
		</ul>
	</Section>
{/if}
