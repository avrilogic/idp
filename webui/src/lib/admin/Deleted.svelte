<script lang="ts">
	// People who are gone for good here, and of whom a program may still have something.
	import UserRoundX from '@lucide/svelte/icons/user-round-x';
	import Row from '#lib/account/Row.svelte';
	import { deletion } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { when } from '#lib/format.js';
	import { ClearingUp, type OpenDeletions } from '#lib/gen/idp/v1/deletion_pb.js';
	import Section from '#lib/look/Section.svelte';
	import type { Loaded } from './loaded.svelte.js';

	let { open, program, loaded }: { open: OpenDeletions; program: string; loaded: Loaded<unknown> } = $props();

	const itself = $derived(open.clearingUp === ClearingUp.SAID);
	const texts = {
		[ClearingUp.SAID]: 'It has heard of it, and says itself when it has cleared up. If they stay here, look into its log.',
		[ClearingUp.NOT_SAID]: 'It has heard of it, but does not say whether it has cleared up. Look there, and tick them off.',
		[ClearingUp.NOT_HEARD]: 'It does not ask what happens here, so it has not heard of it. Look there, delete what is left of them, and tick them off.',
		[ClearingUp.UNSPECIFIED]: ''
	};
	const more = $derived(Number(open.count) > open.accounts.length ? ` These are the first ${open.accounts.length} of ${open.count}.` : '');
</script>

<Section id="deleted" title="Deleted accounts" text="Gone for good here, and maybe not in {program}. {texts[open.clearingUp]} idp has no names any more, only the ids.{more}">
	<ul class="rows">
		{#each open.accounts as { id, goneAt } (id)}
			<Row icon={UserRoundX} title={id} text="Gone since {when(goneAt)}">
				{#snippet acts()}
					{#if !itself}
						<Button
							variant="ghost"
							size="sm"
							class="act"
							disabled={loaded.busy}
							aria-label="Tick off {id}"
							onclick={() => loaded.act(() => deletion.closeDeletion({ programId: open.programId, accountId: id }), 'Ticked off')}>Tick off</Button
						>
					{/if}
				{/snippet}
			</Row>
		{/each}
	</ul>
</Section>
