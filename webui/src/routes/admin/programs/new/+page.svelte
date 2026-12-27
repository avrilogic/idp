<script lang="ts">
	import { useSearchParams } from 'runed/kit';
	import * as v from 'valibot';
	import ByHand from '#lib/admin/ByHand.svelte';
	import ByLine from '#lib/admin/ByLine.svelte';
	import * as Tabs from '#lib/components/ui/tabs/index.js';

	const ways = v.picklist(['line', 'hand']);
	const params = useSearchParams(v.object({ how: v.optional(v.fallback(ways, 'line'), 'line') }), { pushHistory: false, noScroll: true });
</script>

{#snippet choice()}
	<Tabs.Root bind:value={() => params.how, (how) => (params.how = v.parse(ways, how))}>
		<Tabs.List aria-label="How it is added">
			<Tabs.Trigger class="text-foreground" value="line">It connects itself</Tabs.Trigger>
			<Tabs.Trigger class="text-foreground" value="hand">By hand</Tabs.Trigger>
		</Tabs.List>
	</Tabs.Root>
{/snippet}

{#if params.how === 'hand'}<ByHand {choice} />{:else}<ByLine {choice} />{/if}
