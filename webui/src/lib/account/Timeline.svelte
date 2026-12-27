<script lang="ts">
	// The last things that happened, with the account or in the whole service.
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import { Button } from '#lib/components/ui/button/index.js';
	import { dayAndTime } from '#lib/format.js';
	import type { Entry } from '#lib/gen/idp/v1/log_pb.js';
	import { sentence } from '#lib/log/words.js';
	import Section from '#lib/look/Section.svelte';

	let {
		entries,
		me = '',
		title = 'What happened',
		all = '/account/log'
	}: { entries: Entry[]; /** Whose it is; empty: everybody is named. */ me?: string; title?: string; /** Where the rest is. */ all?: string } =
		$props();
</script>

<Section id="log" {title}>
	{#snippet acts()}<Button variant="ghost" size="sm" class="act" href={all}>Show all</Button>{/snippet}
	<ol class="time">
		{#each entries as e (e.number)}
			{@const refused = e.action === 'session.refuse'}
			<li class:warn={refused}>
				<i></i>
				<div>
					<b>{sentence(e, me)}</b>
					<small>{dayAndTime(timestampDate(e.at!))}{e.address && `, from ${e.address}`}</small>
				</div>
				{#if refused && me}<div class="row-acts"><Button variant="ghost" size="sm" class="act" href="#ways">Not you?</Button></div>{/if}
			</li>
		{/each}
	</ol>
</Section>
