<script lang="ts">
	// What somebody is told, and on which way: by idp, and by each program that
	// they use. Every choice counts at once.
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import AtSign from '@lucide/svelte/icons/at-sign';
	import BellOff from '@lucide/svelte/icons/bell-off';
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import { useSearchParams } from 'runed/kit';
	import { onMount } from 'svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import { toast } from 'svelte-sonner';
	import * as v from 'valibot';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { address, errorText, notification } from '#lib/api.js';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import Choose from '#lib/components/Choose.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { Address } from '#lib/gen/idp/v1/address_pb.js';
	import type { ProgramWays } from '#lib/gen/idp/v1/channel_pb.js';
	import type { OwnProgram, Way } from '#lib/gen/idp/v1/notification_pb.js';
	import { MailWay, WaysPreset } from '#lib/gen/idp/v1/ways_pb.js';
	import { frames } from '#lib/look/frames.js';
	import { look } from '#lib/look/look.svelte.js';
	import Tile from '#lib/look/Tile.svelte';
	import IdpWays from '#lib/notifications/IdpWays.svelte';
	import { presetNames } from '#lib/notifications/kinds.js';
	import OfProgram from '#lib/notifications/OfProgram.svelte';
	import { afterQuiet, before, beforeEverywhere, beforeQuiet, knownBy, label, silent, type Said } from '#lib/notifications/places.js';

	const params = useSearchParams(v.object({ of: v.optional(v.fallback(v.string(), 'idp'), 'idp') }), { pushHistory: false, noScroll: true });

	let addresses = $state.raw<Address[]>([]);
	let now = $state.raw<{ preset: WaysPreset; ways: Way[] }>();
	let programs = $state.raw<OwnProgram[]>([]);
	const said = new SvelteMap<string, Said>();
	/** What is being changed: `idp`, or a program. */
	let busy = $state('');
	let question = $state<Question | null>(null);
	let done = $state('');

	const { Mark } = $derived(frames[look.id]);
	const places = $derived(programs.map((p) => ({ id: p.id, name: p.name, said: said.get(p.id) ?? before(p) })));
	const asking = $derived(places.some((p) => p.said.is === 'asked'));
	const following = $derived(programs.filter((p) => p.takesAddress));
	const mailed = $derived(addresses.find((a) => a.mails)?.id ?? '');
	/** The address that is used for everything; empty: there are several. */
	const everywhere = $derived(following.every((p) => knownBy(p, addresses) === mailed) ? mailed : '');

	async function act(place: string, what: () => Promise<unknown>, text = '') {
		busy = place;
		done = '';
		try {
			await what();
			if (text) toast.success(text);
		} catch (err) {
			toast.error(errorText(err));
			// What is shown is what counts.
			await load().catch(() => {});
		} finally {
			busy = '';
		}
	}
	async function load() {
		const [all, ways] = await Promise.all([address.listAddresses({}), notification.getWays({})]);
		addresses = all.addresses.filter((a) => !a.recoveryUntil);
		now = ways;
	}
	/** Each for itself: nobody waits for one that is slow. */
	async function askOne(program: OwnProgram) {
		said.set(program.id, { is: 'asked' });
		try {
			const { ways, link } = await notification.getProgramWays({ programId: program.id });
			said.set(program.id, { is: 'there', ways: ways!, link });
		} catch (err) {
			const why = silent(err);
			if (!why) toast.error(errorText(err));
			said.set(program.id, why ?? { is: 'away' });
		}
	}
	onMount(() => {
		void act('all', load);
		notification.listOwnPrograms({}).then(
			(all) => {
				programs = all.programs;
				for (const p of programs) if (before(p).is === 'asked') void askOne(p);
			},
			(err) => toast.error(errorText(err))
		);
	});

	const mailTo = (id: string) =>
		act(
			'idp',
			async () => {
				await confirm.around(() => address.setMailAddress({ id }));
				await load();
			},
			'Mails go there from now on. All your addresses are told'
		);
	const choosePreset = (preset: WaysPreset) => act('idp', async () => void (now = await notification.choosePreset({ preset })));
	const choose = ({ kind, listed, mail, addressId }: Way, change: Partial<Pick<Way, 'listed' | 'mail' | 'addressId'>>) =>
		act('idp', async () => void (now = await notification.chooseWay({ kind, listed, mail, addressId, ...change })));

	/** Changes something in a program. If it goes away meanwhile, it shows that. */
	const inProgram = ({ id }: OwnProgram, what: () => Promise<{ ways?: ProgramWays }>) =>
		act(id, async () => {
			try {
				const { ways } = await what();
				const before = said.get(id);
				said.set(id, { is: 'there', ways: ways!, link: before?.is === 'there' ? before.link : '' });
			} catch (err) {
				const why = silent(err);
				if (why) said.set(id, why);
				throw err;
			}
		});
	const knowsBy = (program: OwnProgram, addressId: string) =>
		act(
			program.id,
			async () => {
				await confirm.around(() => address.setProgramAddress({ programId: program.id, addressId }));
				programs = programs.map((p) => (p.id === program.id ? { ...p, addressId } : p));
			},
			`${program.name} knows you by it from now on. All your addresses are told`
		);

	const useEverywhere = (id: string) =>
		act(
			'all',
			async () => {
				await confirm.around(() => address.useAddressEverywhere({ id }));
				programs = programs.map((p) => (p.takesAddress ? { ...p, addressId: id } : p));
				await load();
			},
			'Used for everything from now on. All your addresses are told'
		);
	const askEverywhere = (id: string) =>
		(question = {
			title: 'One address for everything?',
			text: beforeEverywhere(addresses.find((a) => a.id === id)!.email, programs),
			button: 'Use it everywhere',
			go: () => useEverywhere(id)
		});

	async function quiet() {
		const preset = WaysPreset.QUIET;
		busy = 'all';
		done = '';
		const there = places.filter((p) => p.said.is === 'there');
		const missed = places.filter((p) => p.said.is === 'away').map((p) => p.name);
		const reached: string[] = [];
		const all = [
			{ name: 'idp', go: async () => void (now = await notification.choosePreset({ preset })) },
			...there.map(({ id, name, said: old }) => ({
				name,
				go: async () => {
					const { ways } = await notification.chooseProgramPreset({ programId: id, preset });
					said.set(id, { is: 'there', ways: ways!, link: old.is === 'there' ? old.link : '' });
				}
			}))
		];
		const ends = await Promise.allSettled(all.map((one) => one.go()));
		ends.forEach((end, i) => {
			if (end.status === 'fulfilled') return void reached.push(all[i]!.name);
			missed.push(all[i]!.name);
			const id = there[i - 1]?.id;
			if (id) said.set(id, silent(end.reason) ?? { is: 'away' });
		});
		done = afterQuiet(reached, missed);
		busy = '';
	}
	const askQuiet = () =>
		(question = {
			title: 'Only what is urgent, everywhere?',
			text: `${beforeQuiet(now!.preset, places)} What guards your accounts still comes at once.`,
			button: 'Do it',
			go: quiet
		});
</script>

<svelte:head><title>What comes, and how · Account</title></svelte:head>

{#snippet ofIdp()}
	<IdpWays {addresses} preset={now!.preset} ways={now!.ways} busy={!!busy} {mailTo} {choosePreset} {choose} />
{/snippet}

{#snippet place(id: string, name: string, words: string, program?: OwnProgram)}
	{@const open = params.of === id}
	{@const away = program && (said.get(id) ?? before(program)).is === 'away'}
	<section class="place" data-open={open || undefined} data-away={away || undefined}>
		<h2>
			<button type="button" aria-expanded={open} aria-controls="place-{id}" onclick={() => (params.of = open ? '' : id)}>
				{#if program}<Tile {program} size={40} />{:else}<span class="place-idp"><Mark size={28} /></span>{/if}
				<span><b>{name}</b><small>{words}</small></span>
				<ChevronDown size={18} aria-hidden="true" />
			</button>
		</h2>
		{#if open}
			<div class="place-body" id="place-{id}">
				{#if program}
					<OfProgram
						{program}
						said={said.get(id) ?? before(program)}
						{addresses}
						busy={!!busy}
						again={() => askOne(program)}
						knowsBy={(address) => knowsBy(program, address)}
						choosePreset={(preset) => inProgram(program, () => notification.chooseProgramPreset({ programId: id, preset }))}
						choose={(kind, way) => inProgram(program, () => notification.chooseProgramWay({ programId: id, kind, ...way }))}
						choosePush={(kind, push) => inProgram(program, () => notification.chooseProgramPush({ programId: id, kind, push }))}
					/>
				{:else}
					{@render ofIdp()}
				{/if}
			</div>
		{/if}
	</section>
{/snippet}

<div class="account ways-page">
	<div class="page-head">
		<a href="/account" class="page-back"><ArrowLeft size={16} />Account</a>
		<div class="page-title">
			<h1>What comes, and how</h1>
			{#if programs.length}
				<p>What idp and your programs tell you, and what of it comes by mail. Programs keep these settings themselves; you can change them there as well.</p>
			{:else}
				<p>Everything stands in idp, at the bell. Here you choose what comes by mail as well.</p>
			{/if}
		</div>
	</div>
	{#if now && programs.length}
		<div class="everywhere">
			<span class="row-icon"><BellOff /></span>
			<div>
				<b>Too many mails?</b>
				<small aria-live="polite">{done || 'At once only what is urgent, in idp and in all your programs that are reached.'}</small>
			</div>
			<Button variant="outline" disabled={!!busy || asking} onclick={askQuiet}>Quiet everywhere</Button>
		</div>
		{#if addresses.length > 1 && following.length}
			<div class="everywhere">
				<span class="row-icon"><AtSign /></span>
				<div>
					<b>One address for everything</b>
					<small>{everywhere ? 'idp and all programs that take one from here use the same.' : 'idp and your programs use different ones.'} Below you can choose for each.</small>
				</div>
				<Choose
					class="max-w-full sm:max-w-72"
					aria-label="The address for everything"
					placeholder="Different ones"
					options={addresses.map((a) => [a.id, a.email] as const)}
					disabled={!!busy}
					bind:value={() => everywhere, (id) => void (id !== everywhere && askEverywhere(id))}
				/>
			</div>
		{/if}
		<div class="places">
			{@render place('idp', 'idp', presetNames[now.preset])}
			{#each programs as p (p.id)}
				{@render place(p.id, p.name, label(said.get(p.id) ?? before(p)), p)}
			{/each}
		</div>
	{:else if now}
		{@render ofIdp()}
	{/if}
</div>
<Ask bind:question />
