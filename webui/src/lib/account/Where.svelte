<script lang="ts">
	// Where somebody is signed in, as a map or as a list, and how to end it.
	import { useSearchParams } from 'runed/kit';
	import { toast } from 'svelte-sonner';
	import * as v from 'valibot';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { errorText, me, visit } from '#lib/api.js';
	import type { Session } from '#lib/gen/idp/v1/me_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { browserName } from './browser.js';
	import Browsers from './Browsers.svelte';
	import Map from './Map.svelte';
	import { plan, type Station } from './map.js';
	import type { Overview } from './overview.svelte.js';
	import Unheard from './Unheard.svelte';

	let { overview, name }: { overview: Overview; name: string } = $props();

	const params = useSearchParams(v.object({ show: v.optional(v.fallback(v.picklist(['map', 'list']), 'map'), 'map') }), {
		pushHistory: false,
		noScroll: true
	});
	const map = $derived(plan(overview.sessions, overview.visits));
	const asMap = $derived(params.show === 'map' && map.stations.length > 0);
	const missing = $derived(
		[
			map.missing.lines && `${map.missing.lines} more ${map.missing.lines === 1 ? 'browser' : 'browsers'}`,
			map.missing.stations && `${map.missing.stations} more ${map.missing.stations === 1 ? 'program' : 'programs'}`
		]
			.filter(Boolean)
			.join(' and ')
	);

	let busy = $state(false);
	let question = $state<Question | null>(null);
	let box = $state<HTMLElement>();

	async function act(what: () => Promise<unknown>, said: string) {
		busy = true;
		try {
			await what();
			toast.success(said);
			await overview.load();
			// What was pressed is gone.
			box?.focus({ preventScroll: true });
		} catch (err) {
			toast.error(errorText(err));
		} finally {
			busy = false;
		}
	}
	const endVisit = (s: Session, { program }: Pick<Station, 'program'>) =>
		(question = {
			title: `Sign out of ${program.name}?`,
			text: `Only on ${s.current ? 'this browser' : browserName(s.browser)}. You stay signed in everywhere else.`,
			button: 'Sign out',
			go: () => act(() => visit.endVisit({ sessionId: s.id, programId: program.id }), `Signed out of ${program.name}`)
		});
	const endSession = (s: Session) =>
		(question = {
			title: `Sign out ${browserName(s.browser)}?`,
			text: 'Also in the programs you use there. If you do not know this browser, change your password, too.',
			button: 'Sign out',
			go: () => act(() => me.endSession({ id: s.id }), 'Signed out')
		});
	const endOthers = () =>
		(question = {
			title: 'Sign out all others?',
			text: 'Only this browser stays signed in. Everywhere else you are signed out, also in programs.',
			button: 'Sign out all others',
			go: () => act(() => me.endOtherSessions({}), 'All others are signed out')
		});
</script>

<Section id="browsers" title="Where you are signed in">
	{#snippet acts()}
		<div class="flex flex-wrap">
			{#if map.stations.length}
				<Button variant="ghost" size="sm" class="act" onclick={() => (params.show = asMap ? 'list' : 'map')}>{asMap ? 'Show as a list' : 'Show as a map'}</Button>
			{/if}
			{#if overview.sessions.length > 1}
				<Button variant="ghost" size="sm" class="act" disabled={busy} onclick={endOthers}>Sign out all others</Button>
			{/if}
		</div>
	{/snippet}
	<div bind:this={box} tabindex="-1" class="outline-none">
		{#if asMap}
			<Map plan={map} photo={overview.photo} {name} {busy} {endVisit} {endSession} />
			<p class="map-hint"><i></i>You are signed in there. Press a stop to sign out.</p>
			{#if missing}<p class="map-hint">Not on the map: {missing}. The list shows all.</p>{/if}
		{:else}
			<Browsers sessions={overview.sessions} visits={overview.visits} {busy} {endVisit} {endSession} />
		{/if}
	</div>
	<Unheard {overview} />
</Section>

<Ask bind:question />
