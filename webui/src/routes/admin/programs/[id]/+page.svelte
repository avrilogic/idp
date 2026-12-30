<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { agent, deletion, outpost, people, program, rights } from '#lib/api.js';
	import AccessCard from '#lib/admin/AccessCard.svelte';
	import Connection from '#lib/admin/Connection.svelte';
	import Deleted from '#lib/admin/Deleted.svelte';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import KeysOf from '#lib/admin/KeysOf.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import MayDo from '#lib/admin/MayDo.svelte';
	import Page from '#lib/admin/Page.svelte';
	import { elsewhere } from '#lib/admin/effect.js';
	import { fromHolder, read } from '#lib/admin/holder.js';
	import { groupNames, namesOf } from '#lib/admin/names.js';
	import ProgramRules from '#lib/admin/ProgramRules.svelte';
	import Roles from '#lib/admin/Roles.svelte';
	import { namesIn } from '#lib/admin/rule.js';
	import { lines, programSettings } from '#lib/admin/schema.js';
	import SettingsFields from '#lib/admin/SettingsFields.svelte';
	import ToEnter from '#lib/admin/ToEnter.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { createForm } from '#lib/form.js';
	import { when } from '#lib/format.js';
	import Section from '#lib/look/Section.svelte';
	import Tile from '#lib/look/Tile.svelte';
	import { Proof } from '#lib/gen/idp/v1/program_pb.js';

	const id = page.params.id!;
	const loaded = new Loaded(async () => {
		const [answer, { groups }, { programs }, all, { outposts }, { keys }, { programs: every }, { programs: may }, { programs: open }] = await Promise.all([
			program.getProgram({ id }),
			people.listGroups({}),
			rights.listRights({ programId: id }),
			rights.listRules({}),
			outpost.listOutposts({}),
			agent.listKeysOf({ of: { case: 'programId', value: id } }),
			program.listPrograms({}),
			rights.getHolderRights({ who: { case: 'programId', value: id } }),
			deletion.listOpenDeletions({})
		]);
		const its = programs[0]!;
		const guard = outposts.find((o) => o.hosts.some((h) => h.programId === id));
		// What an outpost guards is proved with the key of the outpost.
		const p = guard ? { ...answer.program!, proof: Proof.NOTHING } : answer.program!;
		const named = await Promise.all(p.access!.peopleIds.map((id) => people.getPerson({ id })));
		const persons = named.map((n) => n.person!);
		const rules = all.rules.map((r) => r.rule!).filter((r) => r.allPrograms || r.programIds.includes(id));
		const ruled = rules.flatMap((r) => r.these.map((h) => read(fromHolder(h))).flatMap((h) => (h.kind === 'person' ? h.id : [])));
		const about = its.grants.flatMap((g) => [g.givenBy, read(fromHolder(g.holder)).kind === 'person' ? read(fromHolder(g.holder)).id : '']);
		const { name, icon, redirects, afterLogout, backchannelLogout, rs256, pkceOptional, mayType, mayMove } = p.settings!;
		const addresses = { redirects: redirects.join('\n'), afterLogout: afterLogout.join('\n'), backchannelLogout };
		reset({ newState: { name, icon, ...addresses, rs256, pkceOptional, mayType, mayMove } });
		const names = await namesOf([...about, ...ruled], persons);
		const actions = new Map(its.actions.map((a) => [`${id} ${a.name}`, a.title]));
		const counts = { connected: Number(answer.connected), keptThere: answer.keptThere === undefined ? undefined : Number(answer.keptThere) };
		const others = new Map(every.map((p) => [p.id, { name: p.settings?.name ?? p.id, icon: p.settings?.icon ?? '' }]));
		return { ...p, ...counts, deleted: open.find((o) => o.programId === id), may, others, guard, access: p.access!, groups, people: persons, rights: its, keys, names, rules, rulesOfAll: all.rules.map((r) => [r.rule!.id, r.rule!.name] as const), about: { ...namesIn(all), groups: groupNames(groups), people: names, actions } };
	});
	const about = () => ({ id, version: loaded.value!.version });
	const name = () => loaded.value!.settings!.name;

	let secret = $state('');
	let key = $state('');
	let question = $state<Question | null>(null);

	const empty = { name: '', icon: '', redirects: '', afterLogout: '', backchannelLogout: '', rs256: false, pkceOptional: false, mayType: false, mayMove: false };
	const { form, errors, submitting, enhance, reset } = createForm(programSettings, empty, (v) => {
		const settings = { ...v, redirects: lines(v.redirects), afterLogout: lines(v.afterLogout) };
		return loaded.save(
			(how) => program.changeProgram({ ...about(), settings }, how),
			'Settings saved',
			`Change the settings of ${name()}`
		);
	});

	const many = (n: number) => (n === 1 ? 'One account' : `${n || 'No'} accounts`);
	const accountsOf = (here: number, there?: number) =>
		`${many(here)} here ${here === 1 ? 'is' : 'are'} connected with it. ` +
		(there === undefined ? 'It does not say whether it keeps any itself.' : there ? `It keeps ${there} itself.` : 'It keeps none itself.');

	const newSecret = () =>
		loaded.act(
			async (how) => {
				secret = (await program.newSecret({ id, key }, how)).secret;
				key = '';
			},
			key ? 'The new key counts now' : 'The new secret counts now',
			`Give ${name()} a new ${key ? 'key' : 'secret'}`
		);
	const remove = () =>
		(question = {
			title: `Remove ${name()}?`,
			text: `Everybody is signed out there, and nobody can sign in to it with their account here any more.${loaded.value!.may.length ? ` It is not ${elsewhere(loaded.value!.may)} any more, either.` : ''}`,
			button: 'Remove',
			go: async () => {
				const removed = await loaded.act(() => program.removeProgram({ id }).then(() => goto('/admin/programs')), 'Program removed');
				if (removed) loaded.value = null;
			}
		});
</script>

<Page title={loaded.value?.settings?.name ?? 'Program'} text={id} {loaded} back={{ href: '/admin/programs', text: 'Programs' }}>
	{#snippet sign({ settings })}<Tile program={{ id, name: settings?.name ?? '', icon: settings?.icon ?? '' }} size={64} />{/snippet}
	{#snippet children(p)}
		<div class="two">
			{#key p.version}
				<AccessCard
					access={p.access}
					groups={p.groups}
					people={p.people}
					busy={loaded.busy}
					roles={!!p.rights.version}
					{id}
					save={(access, seen) => loaded.act((how) => program.setAccess({ ...about(), access, seen }, how), 'Saved who may use it', `Change who may use ${name()}`)}
				/>
			{/key}
			<div>
				{#if p.proof !== Proof.NOTHING}
					{#key p.version}<Connection program={p} may={p.may} {loaded} />{/key}
				{/if}
				{#if p.guard}
					<Section id="guard" title="An outpost guards it" text="The app has no login of its own. The outpost signs people in, and tells it who they are.">
						<Button variant="outline" size="sm" href="/admin/outposts/{p.guard.id}">To the outpost {p.guard.name}</Button>
					</Section>
				{:else if !p.connection}
					<Section id="enter" title="Enter this in the program" text={secret && 'The new secret is shown only now.'}>
						<div class="grid gap-4"><ToEnter {id} {secret} /></div>
					</Section>
				{/if}
				{#if p.proof !== Proof.NOTHING && !p.connection}
					{@const what = p.proof === Proof.KEY ? 'key' : 'secret'}
					<Section
						id="proof"
						title={p.proof === Proof.KEY ? 'Its key' : 'Its secret'}
						text={p.secrets.length > 1
							? `Two count: of ${when(p.secrets[0])} and of ${when(p.secrets[1])}. With another new one, the older stops working.`
							: `Of ${when(p.secrets[0])}. It goes on working beside a new one, until you make yet another.`}
					>
						<div class="grid gap-3">
							{#if what === 'key'}
								<Textarea class="font-mono" rows={4} aria-label="Another public key" placeholder={'{"kty": "EC", …}'} bind:value={key} />
							{/if}
							<Button
								class="justify-self-start"
								variant="outline"
								size="sm"
								disabled={loaded.busy || (what === 'key' && !key.trim())}
								onclick={newSecret}>New {what}</Button
							>
						</div>
					</Section>
				{/if}
			</div>
		</div>

		{#if p.rights.version || p.rights.waiting || p.rights.failed}
			<Roles rights={p.rights} program={name()} groups={groupNames(p.groups)} people={p.names} others={p.others} {loaded} />
			{#if p.rights.version}<ProgramRules rights={p.rights} program={name()} rules={p.rules} names={p.about} {loaded} />{/if}
		{/if}

		{#if p.may.length}
			<MayDo
				title="What it may do elsewhere"
				text="By itself, with nobody in front of it."
				programs={p.may}
				icons={new Map([...p.others].map(([id, { icon }]) => [id, icon]))}
				groups={groupNames(p.groups)}
				rules={new Map(p.rulesOfAll)}
				itself={id}
			/>
		{/if}

		{#if p.keys.length}
			<KeysOf keys={p.keys} programs={new Map([[id, { name: name(), actions: p.rights.actions }]])} only={id} {loaded} />
		{/if}

		{#if p.deleted}<Deleted open={p.deleted} program={name()} {loaded} />{/if}

		<Section id="settings" title="Settings" text={accountsOf(p.connected, p.keptThere)}>
			<form class="grid max-w-2xl gap-5" method="POST" novalidate use:enhance>
				<SettingsFields bind:form={$form} errors={$errors} secret={p.proof === Proof.SECRET} proves={p.proof !== Proof.NOTHING} />
				<Button class="justify-self-start" type="submit" size="sm" disabled={$submitting || loaded.busy}>Save settings</Button>
			</form>
		</Section>

		<div class="account-end">
			<p>Not needed any more? Everybody is signed out there.</p>
			<Button variant="destructive" size="sm" disabled={loaded.busy} onclick={remove}>Remove this program</Button>
		</div>
	{/snippet}
</Page>

<Ask bind:question />
