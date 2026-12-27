<script lang="ts">
	// The browsers signed in to this account with the programs below them.
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { when } from '#lib/format.js';
	import type { Session } from '#lib/gen/idp/v1/me_pb.js';
	import type { Visit } from '#lib/gen/idp/v1/visit_pb.js';
	import Tile from '#lib/look/Tile.svelte';
	import type { Program } from '#lib/look/way.js';
	import { browserName } from './browser.js';
	import BrowserIcon from './BrowserIcon.svelte';

	let {
		sessions,
		visits,
		busy,
		endVisit,
		endSession
	}: {
		sessions: Session[];
		visits: Visit[];
		busy: boolean;
		endVisit: (s: Session, at: { program: Program }) => unknown;
		endSession: (s: Session) => unknown;
	} = $props();
</script>

<ul class="rows">
	{#each sessions as s (s.id)}
		<li>
			<span class="row-icon"><BrowserIcon userAgent={s.browser} /></span>
			<div>
				<b><span title={s.browser}>{browserName(s.browser)}</span>{#if s.current}<Badge variant="secondary">This browser</Badge>{/if}</b>
				<small>Last used {when(s.usedAt)}, {s.typedIn ? 'password typed in a program' : 'signed in'} {when(s.createdAt)}, from {s.address}</small>
			</div>
			<div class="row-acts">
				{#if !s.current}
					<Button variant="ghost" size="sm" class="act" disabled={busy} aria-label="Sign out {browserName(s.browser)}" onclick={() => endSession(s)}>Sign out</Button>
				{/if}
			</div>
		</li>
		{#each visits.filter((v) => v.sessionId === s.id) as v (v.programId)}
			{@const program = { id: v.programId, name: v.programName, icon: v.programIcon }}
			<li class="below">
				<Tile {program} size={32} />
				<div><b>{program.name}</b><small>Signed in {when(v.signedInAt)}</small></div>
				<div class="row-acts">
					<Button variant="ghost" size="sm" class="act" disabled={busy} aria-label="Sign out of {program.name}" onclick={() => endVisit(s, { program })}>Sign out</Button>
				</div>
			</li>
		{/each}
	{/each}
</ul>
