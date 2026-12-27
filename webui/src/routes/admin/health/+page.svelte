<script lang="ts">
	import BookText from '@lucide/svelte/icons/book-text';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleMinus from '@lucide/svelte/icons/circle-minus';
	import DatabaseBackup from '@lucide/svelte/icons/database-backup';
	import Eye from '@lucide/svelte/icons/eye';
	import Fence from '@lucide/svelte/icons/fence';
	import HeartPulse from '@lucide/svelte/icons/heart-pulse';
	import Hourglass from '@lucide/svelte/icons/hourglass';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import LogOut from '@lucide/svelte/icons/log-out';
	import Mail from '@lucide/svelte/icons/mail';
	import Server from '@lucide/svelte/icons/server';
	import ShieldAlert from '@lucide/svelte/icons/shield-exclamation-point';
	import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
	import type { Component } from 'svelte';
	import { health } from '#lib/api.js';
	import { describe } from '#lib/admin/health.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { stateOf } from '#lib/admin/state.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { HealthState } from '#lib/gen/idp/v1/health_pb.js';
	import Section from '#lib/look/Section.svelte';

	const loaded = new Loaded(() => health.getHealth({}));
	const icons: Record<string, Component> = {
		backup: DatabaseBackup,
		journal: BookText,
		mail: Mail,
		logouts: LogOut,
		keys: KeyRound,
		passwords: Hourglass,
		refused: ShieldAlert,
		copy: Server,
		witness: Eye,
		stranger: Fence
	};
</script>

<Page title="Health" text="Whether idp does its work." {loaded}>
	{#snippet actions()}
		<Button variant="outline" onclick={loaded.load}>Look again</Button>
	{/snippet}
	{#snippet children(value)}
		<Section id="watched" title={stateOf(value, [], true, []).title} text="Version {value.version}">
			<ul class="rows">
				{#each value.items as item (item.name)}
					{@const { title, text, advice } = describe(item)}
					{@const Icon = icons[item.name] ?? HeartPulse}
					<li>
						<span class="row-icon"><Icon /></span>
						<div>
							<b>{title}</b><small>{text}</small>
							{#if advice}<p class="mt-1 text-sm">{advice}</p>{/if}
						</div>
						{#if item.state === HealthState.LATE}
							<span class="verdict todo"><TriangleAlert size={18} />Look at it</span>
						{:else if item.state === HealthState.OFF}
							<span class="verdict"><CircleMinus size={18} />Off</span>
						{:else}
							<span class="verdict good"><CircleCheck size={18} />Good</span>
						{/if}
					</li>
				{/each}
			</ul>
		</Section>
		{#if value.instances.length}
			<Section id="instances" title="Two instances" text="One answers people, the other one has a copy of everything and takes over.">
				<ul class="rows">
					{#each value.instances as one (one.number)}
						<li>
							<span class="row-icon"><Server /></span>
							<div>
								<b>Instance {one.number}</b>
								<small>{one.version ? `Version ${one.version}` : 'Not to be reached'}</small>
								{#if one.problem}<p class="mt-1 text-sm">{one.problem}</p>{/if}
							</div>
							{#if one.writes}
								<span class="verdict good"><CircleCheck size={18} />Answers people</span>
							{:else if one.ready}
								<span class="verdict good"><CircleCheck size={18} />Ready</span>
							{:else}
								<span class="verdict todo"><TriangleAlert size={18} />Not ready</span>
							{/if}
						</li>
					{/each}
				</ul>
				<p class="mt-3 text-sm">
					To change over, on the machine of the one that writes: <code>docker compose exec idp /idp instance hand-over</code>
				</p>
			</Section>
		{/if}
	{/snippet}
</Page>
