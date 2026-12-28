<script lang="ts">
	// What a program says that can be done in it, and who has which role
	// (US1, US2.3, US4, US7).
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import Globe from '@lucide/svelte/icons/globe';
	import Hourglass from '@lucide/svelte/icons/hourglass';
	import Lightbulb from '@lucide/svelte/icons/lightbulb';
	import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
	import UsersRound from '@lucide/svelte/icons/users-round';
	import { timestampDate } from '@bufbuild/protobuf/wkt';
	import Row from '#lib/account/Row.svelte';
	import { rights as calls } from '#lib/api.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { dayAndTime, short } from '#lib/format.js';
	import type { Grant, ProgramRights, Role } from '#lib/gen/idp/v1/rights_pb.js';
	import Person from '#lib/look/Person.svelte';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import Actions from './Actions.svelte';
	import AskWeighed, { type WeighedQuestion } from './AskWeighed.svelte';
	import { cameSince, untilText, usedText } from './effect.js';
	import { read, fromHolder } from './holder.js';
	import type { Loaded } from './loaded.svelte.js';

	let {
		rights,
		program,
		groups,
		people,
		others,
		loaded
	}: {
		rights: ProgramRights;
		/** What it is called here. */
		program: string;
		groups: Map<string, string>;
		people: Map<string, string>;
		/** The other programs, by id. */
		others: Map<string, { name: string; icon: string }>;
		loaded: Loaded<unknown>;
	} = $props();

	const id = $derived(rights.programId);
	const here = $derived(`/admin/programs/${id}`);
	const everyone = $derived(rights.roles.filter((r) => r.everyone));
	const titles = $derived(new Map(rights.roles.map((r) => [r.id, r.title])));

	const who = (g: Grant) => {
		const { kind, id } = read(fromHolder(g.holder));
		const name = kind === 'all' ? 'Everybody' : kind === 'program' ? (others.get(id)?.name ?? id) : ((kind === 'group' ? groups : people).get(id) ?? 'Somebody');
		return { kind, id, name };
	};
	const about = (g: Grant) =>
		[g.holder?.who.case === 'programId' && 'for itself', untilText(g.until), g.why && `“${g.why}”`, `by ${g.givenBy ? (people.get(g.givenBy) ?? 'somebody who is gone') : 'the command line'}, ${short(timestampDate(g.givenAt!))}`]
			.concat(g.holder?.who.case === 'programId' ? usedText(g.usedAt) : [])
			.filter(Boolean)
			.join(' · ');

	let shown = $state('');
	const role = $derived(rights.roles.find((r) => r.id === shown) ?? rights.roles[0]);
	const since = $derived(role ? cameSince(role, rights).length : 0);

	/** A change arrives within moments: look again a few times, without the rest of the page. */
	let heard = $derived(rights.heard);
	let looks = 0;
	$effect(() => {
		if (!heard || heard.arrived || looks >= 4) return;
		const soon = setTimeout(async () => {
			looks++;
			const again = await calls.listRights({ programId: id }).catch(() => null);
			if (again) heard = again.programs[0]?.heard;
		}, 1200);
		return () => clearTimeout(soon);
	});
	const arrival = $derived.by(() => {
		if (!heard?.at) return { good: false, title: 'It has not asked for its roles yet', text: 'It does so when it starts with roles from idp.' };
		const at = dayAndTime(timestampDate(heard.at));
		if (heard.compares) return { good: false, title: 'It compares only', text: `Its own roles still count, and its log says where these would differ. Last heard: ${at}.` };
		if (!heard.arrived) return { good: false, title: 'The last change has not arrived yet', text: `It last asked: ${at}. Until it asks again it goes by what it has.` };
		return { good: true, title: 'It has all this as it stands here', text: `Last heard: ${at}` };
	});

	let question = $state<WeighedQuestion | null>(null);
	function take(g: Grant) {
		const [{ name }, title] = [who(g), titles.get(g.role) ?? 'a role'];
		question = {
			title: `Take “${title}” from ${name}?`,
			text: 'It ends at once.',
			button: 'Take away',
			change: { case: 'takeRole', value: { grantId: g.id } },
			go: (seen) => loaded.act(() => calls.takeRole({ grantId: g.id, seen }), `${name} no longer has “${title}”`)
		};
	}
	function remove(r: Role) {
		question = {
			title: `Remove the role “${r.title}”?`,
			text: 'Whoever has it loses it at once.',
			button: 'Remove',
			change: { case: 'removeOwnRole', value: { role: r.id } },
			go: (seen) => loaded.act(() => calls.removeOwnRole({ role: r.id, seen }), `The role “${r.title}” is gone`)
		};
	}
</script>

<Section id="roles" title="Who has which role" text="A role also lets into {program}.">
	{#snippet acts()}
		{#if rights.roles.length}<Button size="sm" href="{here}/give">Give a role</Button>{/if}
	{/snippet}
	<ul class="rows">
		{#if rights.waiting}
			<Row
				icon={Lightbulb}
				title={rights.waiting.putOff ? `Version ${rights.waiting.version} still waits` : `Version ${rights.waiting.version} gives more`}
				text={rights.version ? `Until you say yes, version ${rights.version} counts.` : 'Until you say yes, no role counts.'}
			>
				{#snippet acts()}<Button size="sm" href="{here}/manifest">Look at it</Button>{/snippet}
			</Row>
		{/if}
		{#if rights.failed}
			<li>
				<span class="row-icon todo"><TriangleAlert /></span>
				<div>
					<b>Its last list has mistakes</b>
					<small>Sent {dayAndTime(timestampDate(rights.failed.at!))}. {rights.version ? `Version ${rights.version} goes on.` : 'No role counts yet.'}</small>
					<ul class="mistakes">
						{#each rights.failed.mistakes as m, i (i)}<li><code>{m.at || '/'}</code> {m.says}</li>{/each}
					</ul>
				</div>
			</li>
		{/if}
		{#each everyone as r (r.id)}
			<li class="with-more">
				<span class="row-icon"><Globe /></span>
				<div><b>Everybody who may use it</b><small>comes with the program</small></div>
				<div class="chips"><span class="chip">{r.title}</span></div>
			</li>
		{/each}
		{#each rights.grants as g (g.id)}
			{@const { kind, name, id: whose } = who(g)}
			<li class="with-more">
				{#if kind === 'person'}<Person {name} size={42} />{:else if kind === 'program'}<Tile program={{ id: whose, name, icon: others.get(whose)?.icon ?? '' }} size={42} />{:else}<span class="row-icon">{#if kind === 'group'}<UsersRound />{:else}<Globe />{/if}</span>{/if}
				<div>
					<b>{#if kind === 'person'}<a href="/admin/people/{whose}#may">{name}</a>{:else if kind === 'group'}<a href="/admin/groups/{whose}">{name}</a>{:else if kind === 'program'}<a href="/admin/programs/{whose}">{name}</a>{:else}{name}{/if}</b>
					<small>{about(g)}</small>
				</div>
				<div class="chips"><span class="chip">{titles.get(g.role) ?? 'The role does not exist any more'}</span></div>
				<div class="row-acts">
					<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} aria-label="Take “{titles.get(g.role) ?? 'this role'}” from {name}" onclick={() => take(g)}>Take away</Button>
				</div>
			</li>
		{/each}
		{#if !rights.grants.length && !everyone.length && rights.version}
			<li><span class="row-icon"><UsersRound /></span><div><b>Nobody has a role yet</b><small>Whoever may use it can do nothing there without one.</small></div></li>
		{/if}
		{#if rights.version}
			<Row icon={arrival.good ? CircleCheck : Hourglass} tone={arrival.good ? 'good' : undefined} title={arrival.title} text={arrival.text} />
		{/if}
	</ul>
</Section>

{#if role}
	<Section id="contents" title="What the roles contain" text="{rights.title}, version {rights.version} of its list.">
		{#snippet acts()}<Button variant="ghost" size="sm" class="act" href="{here}/role">New role of your own</Button>{/snippet}
		<div class="pills" role="group" aria-label="Role to look at">
			{#each rights.roles as r (r.id)}
				<button type="button" aria-pressed={r.id === role.id} onclick={() => (shown = r.id)}>{r.title}</button>
			{/each}
		</div>
		<div class="role">
			{#if role.own}
				<p><Badge variant="secondary">Made here</Badge> It never grows by itself.</p>
			{:else if role.help}
				<p>{role.help}</p>
			{/if}
			{#if role.actions.length}<Actions actions={rights.actions.filter((a) => role.actions.includes(a.name))} />{:else}<p class="quiet">It contains nothing.</p>{/if}
			{#if role.own}
				{#if since}<p class="quiet">{since === 1 ? 'One action has' : `${since} actions have`} come since you chose these.</p>{/if}
				<div class="flex gap-2">
					<Button variant="outline" size="sm" href="{here}/role?role={encodeURIComponent(role.id)}">Change</Button>
					<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} onclick={() => remove(role)}>Remove</Button>
				</div>
			{/if}
		</div>
	</Section>
{/if}

<AskWeighed bind:question {groups} here={id} />
