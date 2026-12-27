<script lang="ts">
	import { page } from '$app/state';
	import Ban from '@lucide/svelte/icons/ban';
	import CalendarDays from '@lucide/svelte/icons/calendar-days';
	import FingerprintPattern from '@lucide/svelte/icons/fingerprint-pattern';
	import LifeBuoy from '@lucide/svelte/icons/life-buoy';
	import RectangleEllipsis from '@lucide/svelte/icons/rectangle-ellipsis';
	import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
	import ShieldUser from '@lucide/svelte/icons/shield-user';
	import Smartphone from '@lucide/svelte/icons/smartphone';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import Row from '#lib/account/Row.svelte';
	import { agent, people, program, rights } from '#lib/api.js';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { count } from '#lib/admin/access.js';
	import Choices from '#lib/admin/Choices.svelte';
	import Effect from '#lib/admin/Effect.svelte';
	import KeysOf from '#lib/admin/KeysOf.svelte';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import MayDo from '#lib/admin/MayDo.svelte';
	import { groupNames } from '#lib/admin/names.js';
	import Page from '#lib/admin/Page.svelte';
	import { username as schema } from '#lib/admin/schema.js';
	import { Weighing } from '#lib/admin/weighing.svelte.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import { when } from '#lib/format.js';
	import Person from '#lib/look/Person.svelte';
	import Section from '#lib/look/Section.svelte';
	import { session } from '#lib/session.svelte.js';

	const id = page.params.id!;
	const loaded = new Loaded(async () => {
		const [found, { groups }, { programs }, may, { rules }, { keys }, its] = await Promise.all([
			people.getPerson({ id }),
			people.listGroups({}),
			program.listPrograms({}),
			rights.getHolderRights({ who: { case: 'accountId', value: id } }),
			rights.listRules({}),
			agent.listKeysOf({ of: { case: 'accountId', value: id } }),
			rights.listRights({})
		]);
		const person = found.person!;
		chosen = person.groupIds;
		reset({ newState: { username: person.username } });
		const actions = new Map(its.programs.map((p) => [p.programId, p.actions]));
		const named = new Map(programs.map((p) => [p.id, { name: p.settings!.name, actions: actions.get(p.id) ?? [] }]));
		return { ...found, person, groups, keys, named, may: may.programs, rules: new Map(rules.map((r) => [r.rule!.id, r.rule!.name])), icons: new Map(programs.map((p) => [p.id, p.settings?.icon ?? ''])) };
	});
	const version = () => loaded.value!.version;
	const myself = id === session.me?.id;

	let chosen = $state.raw<string[]>([]);
	const moved = $derived([...chosen].sort().join() !== [...(loaded.value?.person.groupIds ?? [])].sort().join());
	let question = $state<Question | null>(null);

	const { form, errors, submitting, enhance, reset } = createForm(schema, { username: '' }, ({ username }) =>
		loaded.save(() => people.setUsername({ id, version: version(), username }), 'Username saved')
	);

	const weighing = new Weighing(() => (moved && loaded.value ? { case: 'setGroups', value: { id, groupIds: chosen } } : null));
	const saveGroups = () =>
		loaded.act(
			(how) => people.setGroups({ id, version: version(), groupIds: chosen, seen: weighing.seen }, how),
			'Groups saved',
			`Change the groups of ${loaded.value!.person.name}`
		);
	const suspend = (name: string, admin: boolean) =>
		(question = {
			title: `Suspend ${name}?`,
			text:
				'They are signed out everywhere, also in programs, and cannot sign in until you let them in again. ' +
				(admin ? 'Their right to administer goes for good.' : 'Nothing is deleted.'),
			button: 'Suspend',
			go: () => loaded.act(() => people.suspendPerson({ id }), `${name} is suspended`)
		});
	const resume = (name: string) => loaded.act(() => people.resumePerson({ id }), `${name} can sign in again`);
	const setAdmin = (name: string, admin: boolean) =>
		loaded.act(
			(how) => people.setAdmin({ id, version: version(), admin }, how),
			admin ? `${name} is an administrator` : `${name} is no administrator any more`,
			admin ? `Make ${name} an administrator` : `Take the right to administer from ${name}`
		);
	/** Which of several addresses stays after a reset. A thief may have added the others, so nothing is chosen before. */
	let theirs = $state('');
	const planReset = (name: string, email: string) =>
		loaded.act(
			(how) => people.planReset({ id, version: version(), email }, how),
			`${name} has been told by mail`,
			`Take away what ${name} signs in with, tomorrow at this time; the way back goes to ${email}`
		);
	const stopReset = () => loaded.act(() => people.stopReset({ id }), 'The reset is stopped');
	const remove = (name: string) =>
		(question = {
			title: `Remove ${name}?`,
			text: 'They are signed out everywhere, also in programs. For 30 days you can bring the account back; then it is gone for good.',
			button: 'Remove',
			go: () => loaded.act(() => people.removePerson({ id }), `${name} is removed`)
		});
	const bringBack = (name: string) => loaded.act(() => people.bringBackPerson({ id }), `${name} can sign in again`);
	const unlock = () => loaded.act(() => people.unlockPassword({ id }), 'The password counts again');
</script>

<Page title={loaded.value?.person.name ?? 'Person'} text={(v) => v.emails.join(', ')} {loaded} back={{ href: '/admin/people', text: 'People' }}>
	{#snippet sign({ person })}<Person name={person.name} size={64} />{/snippet}
	{#snippet badges({ person })}
		{#if person.admin}<Badge>Administrator</Badge>{/if}
		{#if person.suspended}<Badge variant="destructive">Suspended</Badge>{/if}
		{#if person.leaving}<Badge variant="destructive">Removed</Badge>{/if}
		{#if !person.protected}<Badge variant="secondary">Password only</Badge>{/if}
	{/snippet}
	{#snippet children(value)}
		{@const { person } = value}
		<div class="two">
			<div>
				<Section id="groups" title="Groups" text="Programs let groups in. Whoever leaves a group is signed out where only that group let them in.">
					{#if value.groups.length}
						<div class="grid gap-4">
							<Choices label="Groups" all={value.groups} bind:chosen disabled={loaded.busy} />
							<Effect {weighing} groups={groupNames(value.groups)} />
							<Button class="justify-self-start" size="sm" disabled={!moved || loaded.busy || !weighing.ready} onclick={saveGroups}>Save groups</Button>
						</div>
					{:else}
						<p class="quiet">There are no groups yet. <a class="underline underline-offset-4" href="/admin/groups">Add one</a>.</p>
					{/if}
				</Section>
				<Section id="username" title="Username" text="For programs that want one. It is never given to somebody else, not even later.">
					<form class="flex items-start gap-2" method="POST" novalidate use:enhance>
						<FormField label="Username" hideLabel errors={$errors.username} class="grow">
							{#snippet children(attrs)}
								<Input type="text" name="name-in-programs" autocapitalize="none" spellcheck="false" bind:value={$form.username} {...attrs} />
							{/snippet}
						</FormField>
						<Button type="submit" variant="outline" disabled={$submitting || loaded.busy}>Save</Button>
					</form>
				</Section>
			</div>
			<div>
			<MayDo title="What they may do" programs={value.may} icons={value.icons} groups={groupNames(value.groups)} rules={value.rules} person={id} />
			<Section id="ways" title="How they sign in">
				{#snippet acts()}<Button variant="ghost" size="sm" class="act" href="/admin/log?person={id}">What happened</Button>{/snippet}
				<ul class="rows">
					<Row icon={FingerprintPattern} title={value.passkeys ? count(value.passkeys, 'passkey', 'passkeys') : 'No passkey'} text={value.passkeys ? 'Finger, face or PIN' : 'The safest way is missing'} />
					<Row icon={Smartphone} title={value.app ? 'Authenticator app' : 'No authenticator app'} text={value.app ? 'A code as the second step' : 'No second step beside the password'} />
					<Row icon={RectangleEllipsis} title={value.passwordSetAt ? 'Password' : 'No password'} text={value.passwordSetAt ? `Set ${when(value.passwordSetAt)}` : 'They sign in without one'}>
						{#snippet acts()}
							{#if value.passwordSetAt && !person.leaving}
								<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} title="After too many wrong tries it does not count any more" onclick={unlock}>Switch on again</Button>
							{/if}
						{/snippet}
					</Row>
					{#if person.protected}
						<Row icon={LifeBuoy} title="Recovery codes" text="{value.recoveryCodesLeft} left" />
					{/if}
					<Row icon={CalendarDays} title="Here since" text={when(value.createdAt)} />
				</ul>
			</Section>
			<KeysOf keys={value.keys} programs={value.named} {loaded} />
			</div>
		</div>

		<Section id="acts" title="What you can do" text={myself ? 'This is you. Another administrator can suspend you or take the right to administer from you.' : undefined}>
			{#if !myself}
				<ul class="rows">
					{#if person.leaving}
						<Row icon={RotateCcw} title="Removed {when(value.leavingSince)}" text="30 days after that the account is gone for good.">
							{#snippet acts()}<Button size="sm" disabled={loaded.busy} onclick={() => bringBack(person.name)}>Bring back</Button>{/snippet}
						</Row>
					{:else}
						<Row
							icon={ShieldUser}
							title={person.admin ? 'Administrator' : 'No administrator'}
							text={person.admin ? 'May change everything here, also other administrators.' : 'With the right to administer they may change everything here.'}
						>
							{#snippet acts()}
								<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} onclick={() => setAdmin(person.name, !person.admin)}>
									{person.admin ? 'Take the right away' : 'Make administrator'}
								</Button>
							{/snippet}
						</Row>
						{#if value.resetAt}
							<Row icon={LifeBuoy} title="Reset planned" text="After {when(value.resetAt)} their ways to sign in are gone. They have been told by mail.">
								{#snippet acts()}<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} onclick={stopReset}>Stop the reset</Button>{/snippet}
							</Row>
						{:else if (person.protected || person.admin) && !person.suspended}
							{@const email = value.emails.length === 1 ? value.emails[0]! : theirs}
							<Row icon={LifeBuoy} title="They have lost everything" text="Takes away what they sign in with, a day later. They are told by mail, can stop it, and come back by the address that is surely theirs.">
								{#snippet acts()}
									<div class="flex flex-wrap items-center justify-end gap-2">
										{#if value.emails.length > 1}
											<Choose
												size="sm"
												class="max-w-60"
												aria-label="Address that is surely theirs"
												placeholder="Which address?"
												options={value.emails.map((e) => [e, e])}
												bind:value={theirs}
											/>
										{/if}
										<Button variant="ghost" size="sm" class="act" disabled={loaded.busy || !email} onclick={() => planReset(person.name, email)}>Reset</Button>
									</div>
								{/snippet}
							</Row>
						{/if}
						{#if person.suspended}
							<Row icon={Ban} title="Suspended" text="Cannot sign in. Nothing is deleted.">
								{#snippet acts()}<Button size="sm" disabled={loaded.busy} onclick={() => resume(person.name)}>Let in again</Button>{/snippet}
							</Row>
						{:else}
							<Row icon={Ban} title="Keep out for now" text="Signed out everywhere, also in programs, until you let them in again.">
								{#snippet acts()}<Button variant="ghost" size="sm" class="act" disabled={loaded.busy} onclick={() => suspend(person.name, person.admin)}>Suspend</Button>{/snippet}
							</Row>
						{/if}
						<Row icon={Trash2} title="Remove the account" text="For 30 days you can bring it back; then it is gone for good.">
							{#snippet acts()}<Button variant="destructive" size="sm" disabled={loaded.busy} onclick={() => remove(person.name)}>Remove</Button>{/snippet}
						</Row>
					{/if}
				</ul>
			{/if}
		</Section>
	{/snippet}
</Page>

<Ask bind:question />
