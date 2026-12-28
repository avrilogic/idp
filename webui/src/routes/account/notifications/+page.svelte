<script lang="ts">
	// What somebody is told, and on which way. Every choice counts at once.
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Check from '@lucide/svelte/icons/check';
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { address, errorText, notification } from '#lib/api.js';
	import Choose from '#lib/components/Choose.svelte';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import type { Address } from '#lib/gen/idp/v1/address_pb.js';
	import { MailWay, type Way, type WaysPreset } from '#lib/gen/idp/v1/notification_pb.js';
	import Section from '#lib/look/Section.svelte';
	import { always, lookOf, mailWays, presets } from '#lib/notifications/kinds.js';
	import { session } from '#lib/session.svelte.js';

	let addresses = $state.raw<Address[]>([]);
	let now = $state.raw<{ preset: WaysPreset; ways: Way[] }>();
	let busy = $state(false);

	const main = $derived(addresses.find((a) => a.mails));
	const options = $derived(addresses.map((a) => [a.id, a.email] as const));
	const several = $derived(addresses.length > 1);
	const parts = $derived.by(() => {
		const ways = now?.ways ?? [];
		return [
			{ id: 'own', title: 'Your account', ways: ways.filter((w) => !w.administration) },
			...(session.me?.admin ? [{ id: 'administration', title: 'Administration', ways: ways.filter((w) => w.administration) }] : [])
		];
	});

	async function act(what: () => Promise<void>, said = '') {
		busy = true;
		try {
			await what();
			if (said) toast.success(said);
		} catch (err) {
			toast.error(errorText(err));
			// What is shown is what counts.
			await load().catch(() => {});
		} finally {
			busy = false;
		}
	}
	async function load() {
		const [all, ways] = await Promise.all([address.listAddresses({}), notification.getWays({})]);
		addresses = all.addresses.filter((a) => !a.recoveryUntil);
		now = ways;
	}
	onMount(() => void act(load));

	const mailTo = (id: string) =>
		act(async () => {
			await confirm.around(() => address.setMailAddress({ id }));
			await load();
		}, 'Mails go there from now on. All your addresses are told');
	const choosePreset = (preset: WaysPreset) => act(async () => void (now = await notification.choosePreset({ preset })));
	const choose = ({ kind, listed, mail, addressId }: Way, change: Partial<Pick<Way, 'listed' | 'mail' | 'addressId'>>) =>
		act(async () => void (now = await notification.chooseWay({ kind, listed, mail, addressId, ...change })));
	/** The one that all mails go to is no choice of its own, so it changes along. */
	const chooseAddress = (way: Way, id: string) => choose(way, { addressId: id === main?.id ? '' : id });
	const addressOf = (way: Way) => (addresses.some((a) => a.id === way.addressId) ? way.addressId : (main?.id ?? ''));
</script>

<svelte:head><title>What comes, and how · Account</title></svelte:head>

<div class="account ways-page">
	<div class="page-head">
		<a href="/account" class="page-back"><ArrowLeft size={16} />Account</a>
		<div class="page-title">
			<h1>What comes, and how</h1>
			<p>Everything stands in idp, at the bell. Here you choose what comes by mail as well.</p>
		</div>
	</div>
	{#if now}
		<Section id="address" title="Where mails go">
			{#if several}
				<Choose
					class="w-full max-w-96"
					aria-label="Where mails go"
					{options}
					disabled={busy}
					bind:value={() => main?.id ?? '', (id) => void (id !== main?.id && mailTo(id))}
				/>
				<p class="quiet mt-3 max-w-prose text-sm">
					What changes how your account is opened goes to all your addresses. If somebody gets into one mailbox, the other one still warns you.
				</p>
			{:else}
				<p>
					To <b class="font-semibold">{main?.email}</b>.
					<span class="quiet">With <a href="/account#me" class="underline underline-offset-4">a second address</a> you can choose, and the other one warns you if somebody gets into this mailbox.</span>
				</p>
			{/if}
		</Section>

		<Section id="how-much" title="How much by mail">
			<RadioGroup.Root
				class="ways-presets"
				aria-labelledby="how-much-title"
				disabled={busy}
				bind:value={() => String(now!.preset), (id) => void choosePreset(Number(id))}
			>
				{#each presets as p (p.id)}
					<label class="ways-preset">
						<RadioGroup.Item value={String(p.id)} />
						<span><b>{p.name}</b><small>{p.text}</small></span>
					</label>
				{/each}
			</RadioGroup.Root>
		</Section>

		{#each parts as part (part.id)}
			<Section id={part.id} title={part.title}>
				<div class="ways" role="group" aria-labelledby="{part.id}-title">
					<div class="ways-head" aria-hidden="true"><span></span><span>In idp</span><span>By mail</span></div>
					<ul>
						{#each part.ways as way (way.kind)}
							{@const { icon: Icon, name, text } = lookOf(way.kind)}
							<li>
								<span class="row-icon"><Icon /></span>
								<div><b>{name}</b><small>{text}</small></div>
								<label class="ways-switch">
									<span>In idp</span>
									<Switch aria-label="{name}, in idp" disabled={busy} bind:checked={() => way.listed, (listed) => void choose(way, { listed })} />
								</label>
								<div class="ways-mail">
									<Choose
										class="w-full"
										aria-label="{name}, by mail"
										options={way.mails.map((m) => [String(m), mailWays[m]] as const)}
										disabled={busy}
										bind:value={() => String(way.mail), (mail) => void (Number(mail) !== way.mail && choose(way, { mail: Number(mail) }))}
									/>
									{#if several && way.mail !== MailWay.NEVER}
										<Choose
											class="w-full"
											size="sm"
											aria-label="{name}, to which address"
											{options}
											disabled={busy}
											bind:value={() => addressOf(way), (id) => void (id !== addressOf(way) && chooseAddress(way, id))}
										/>
									{/if}
								</div>
							</li>
						{/each}
					</ul>
				</div>
			</Section>
		{/each}
		<p class="quiet text-sm">“Once a day” is one mail in the morning with everything since the last one. It does not come if nothing happened.</p>

		<Section id="always" title="Always by mail, at once" text="Nobody can switch these off. Whoever got into your account would do that first.">
			<ul class="ways-always">
				{#each [...always.everybody, ...(session.me?.admin ? always.admins : [])] as what (what)}<li><Check strokeWidth={2.5} />{what}</li>{/each}
			</ul>
		</Section>
	{/if}
</div>
