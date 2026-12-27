<script lang="ts">
	// Which look, which colours, how bright; all of it kept in this browser.
	import Check from '@lucide/svelte/icons/check';
	import { setMode, setTheme, theme, userPrefersMode } from 'mode-watcher';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { defaultTheme, themes } from '#lib/themes.js';
	import { frames } from './frames.js';
	import { look } from './look.svelte.js';
	import { looks } from './looks.js';
	import Section from './Section.svelte';

	const modes = [
		{ id: 'light', name: 'Light' },
		{ id: 'dark', name: 'Dark' },
		{ id: 'system', name: 'Like the system' }
	] as const;
	const current = $derived(theme.current || defaultTheme);
</script>

<Section id="looks" title="How idp looks">
	<div class="looks" style="--picked: var(--primary)">
		{#each looks as l (l.id)}
			{@const { Mini } = frames[l.id]}
			<button type="button" class="look" aria-pressed={look.id === l.id} onclick={() => look.choose(l.id)}>
				<span class="look-mini" data-look={l.id} data-theme={l.theme}><Mini /></span>
				<span class="look-name">{l.name}{#if look.id === l.id}<Check strokeWidth={2.5} />{/if}</span>
			</button>
		{/each}
	</div>
	<div class="mt-7 flex flex-wrap gap-x-12 gap-y-5">
		<div role="group" aria-labelledby="colours">
			<p class="mb-1 text-sm font-medium" id="colours">Colour</p>
			<div class="-ml-1.5 flex flex-wrap gap-1">
				{#each themes as t (t.id)}
					<button type="button" class="swatch" data-theme={t.id} aria-label={t.name} title={t.name} aria-pressed={current === t.id} onclick={() => setTheme(t.id)}><i></i></button>
				{/each}
			</div>
		</div>
		<div>
			<p class="mb-2 text-sm font-medium" id="brightness">Brightness</p>
			<ToggleGroup.Root
				type="single"
				variant="outline"
				aria-labelledby="brightness"
				value={userPrefersMode.current}
				onValueChange={(v) => v && setMode(v as (typeof modes)[number]['id'])}
			>
				{#each modes as m (m.id)}<ToggleGroup.Item value={m.id}>{m.name}</ToggleGroup.Item>{/each}
			</ToggleGroup.Root>
		</div>
	</div>
	<p class="mt-5 text-sm text-muted-foreground">Kept in this browser, also for signing in. <a href="/themes" class="underline underline-offset-4">All components in each colour</a></p>
</Section>
