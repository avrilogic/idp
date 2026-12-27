<script lang="ts">
	// How somebody signs in, and what they can change about it.
	import { timestampDate, type Timestamp } from '@bufbuild/protobuf/wkt';
	import FingerprintPattern from '@lucide/svelte/icons/fingerprint-pattern';
	import LifeBuoy from '@lucide/svelte/icons/life-buoy';
	import LinkIcon from '@lucide/svelte/icons/link';
	import Plus from '@lucide/svelte/icons/plus';
	import RectangleEllipsis from '@lucide/svelte/icons/rectangle-ellipsis';
	import Smartphone from '@lucide/svelte/icons/smartphone';
	import { toast } from 'svelte-sonner';
	import Ask, { type Question } from '#lib/components/Ask.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { errorText, factor } from '#lib/api.js';
	import { onDay, short } from '#lib/format.js';
	import type { Link, Passkey } from '#lib/gen/idp/v1/factor_pb.js';
	import Section from '#lib/look/Section.svelte';
	import AppDialog from './AppDialog.svelte';
	import { browserName } from './browser.js';
	import { confirm } from './confirm.svelte.js';
	import GoogleMark from './GoogleMark.svelte';
	import More from './More.svelte';
	import type { Overview } from './overview.svelte.js';
	import { makePasskey, passkeysWork } from './passkey.js';
	import PasswordDialog from './PasswordDialog.svelte';
	import { protection } from './protection.js';
	import RecoveryCodes from './RecoveryCodes.svelte';
	import RenameDialog from './RenameDialog.svelte';
	import Row from './Row.svelte';
	import { leave } from './trip.js';

	let { overview }: { overview: Overview } = $props();
	const factors = $derived(overview.factors);

	let busy = $state(false);
	let codes = $state<string[]>([]);
	let password = $state(false);
	let app = $state<{ secret: string; address: string } | null>(null);
	let renaming = $state<Passkey | null>(null);
	let question = $state<Question | null>(null);

	const isProtected = $derived(!!factors && protection(factors).safe);

	/** Makes a change, after the person has confirmed it if need be. */
	async function change(call: () => Promise<object>, said: string) {
		const answer = await confirm.around(call);
		if ('recoveryCodes' in answer) codes = answer.recoveryCodes as string[];
		toast.success(said);
		await overview.load(); // it may have signed others out
	}

	/** Runs what a button does; a refusal is shown. */
	async function act(what: () => Promise<unknown>) {
		busy = true;
		try {
			await what();
		} catch (err) {
			toast.error(errorText(err));
		} finally {
			busy = false;
		}
	}
	/** Asks before something is removed. */
	const remove = (title: string, text: string, call: () => Promise<object>, said: string) =>
		(question = { title, text, button: 'Remove', go: () => act(() => change(call, said)) });
	const used = (t?: Timestamp) => (t ? `last used ${short(timestampDate(t))}` : 'not used yet');

	const addPasskey = () =>
		act(async () => {
			const { question, options } = await confirm.around(() => factor.askNewPasskey({}));
			const answer = await makePasskey(options);
			await change(() => factor.addPasskey({ question, answer, name: browserName(navigator.userAgent) }), 'Passkey added');
		});
	const newApp = () => act(async () => (app = await confirm.around(() => factor.newApp({}))));
	const newCodes = () => act(() => change(() => factor.newRecoveryCodes({}), 'The old codes do not work any more'));

	const link = (upstream: string) =>
		act(async () => {
			const { address } = await confirm.around(() => factor.askNewLink({ upstream }));
			await leave(address, { for: 'link' });
		});

	const others = 'All other browsers are signed out.';
	const plainAgain = 'Then one step is enough again to open your account, and the recovery codes are gone.';
	function removePasskey(p: Passkey) {
		const last = factors?.passkeys.length === 1 && !factors.appAddedAt;
		const text = `It does not open your account any more. ${last ? `${plainAgain} ` : ''}${others}`;
		remove(`Remove the passkey “${p.name}”?`, text, () => factor.removePasskey({ id: p.id }), 'Passkey removed');
	}
	const removeLink = (l: Link) =>
		remove(
			`Remove the link to ${l.name}?`,
			`${l.shown || 'That account'} does not open yours any more. ${others}`,
			() => factor.removeLink({ id: l.id }),
			'Link removed'
		);
	const removeApp = () =>
		remove(
			'Remove the authenticator app?',
			`Its codes do not work any more. ${factors?.passkeys.length ? '' : `${plainAgain} `}${others}`,
			() => factor.removeApp({}),
			'App removed'
		);
	const removePassword = () =>
		remove(
			'Remove the password?',
			`You sign in with ${factors?.passkeys.length ? 'a passkey' : factors?.links[0]?.name} only. If you lose that, coming back is harder. ${others}`,
			() => factor.removePassword({}),
			'Password removed'
		);
	/** Programs that may ask for it see it, so it can be kept from them. */
	const onlyHere = (yes: boolean) =>
		act(() => change(() => factor.setOnlyHere({ onlyHere: yes }), yes ? 'It works only here now' : 'It works in programs that may ask for it'));
	const passwordActs = $derived(
		factors?.passwordSetAt
			? [
					factors.onlyHere ? { name: 'Allow it in programs', go: () => onlyHere(false) } : { name: 'Type it only here', go: () => onlyHere(true) },
					...(factors.passkeys.length || factors.links.length ? [{ name: 'Remove', go: removePassword }] : [])
				]
			: []
	);
</script>

{#snippet small(name: string, go: () => unknown, disabled = false, label?: string)}
	<Button variant="ghost" size="sm" class="act" disabled={busy || disabled} aria-label={label} onclick={go}>{name}</Button>
{/snippet}

<Section id="ways" title="How you sign in">
	{#snippet acts()}
		<Button variant={isProtected ? 'ghost' : 'default'} size="sm" class={isProtected ? 'act' : ''} disabled={busy || !factors || !passkeysWork()} onclick={addPasskey}>
			<Plus />Add a passkey
		</Button>
	{/snippet}
	{#if factors}
		<ul class="rows">
			{#each factors.passkeys as p (p.id)}
				<Row icon={FingerprintPattern} title={p.name} text="Passkey, {used(p.usedAt)}, added {onDay(p.createdAt)}">
					{#snippet acts()}
						<More
							of="the passkey {p.name}"
							disabled={busy}
							acts={[
								{ name: 'Rename', go: () => (renaming = p) },
								{ name: 'Remove', go: () => removePasskey(p) }
							]}
						/>
					{/snippet}
				</Row>
			{:else}
				<Row icon={FingerprintPattern} title="No passkey yet" text="Sign in with your finger, face or PIN. A fake page cannot use it." />
			{/each}

			<Row
				icon={RectangleEllipsis}
				title="Password"
				text={factors.passwordSetAt ? `Last changed on ${onDay(factors.passwordSetAt)}${factors.onlyHere ? '. You type it only here' : ''}` : 'You have none'}
			>
				{#snippet acts()}
					{@render small(factors.passwordSetAt ? 'Change' : 'Set a password', () => (password = true), false, factors.passwordSetAt ? 'Change the password' : undefined)}
					{#if passwordActs.length}<More of="the password" disabled={busy} acts={passwordActs} />{/if}
				{/snippet}
			</Row>

			<Row
				icon={Smartphone}
				title="Authenticator app"
				text={factors.appAddedAt ? `Added on ${onDay(factors.appAddedAt)}` : 'Shows a code that you enter as the second step'}
			>
				{#snippet acts()}
					{@render small(factors.appAddedAt ? 'Replace' : 'Add an app', newApp, !(factors.passwordSetAt || factors.links.length), factors.appAddedAt ? 'Replace the app' : undefined)}
					{#if factors.appAddedAt}<More of="the app" disabled={busy} acts={[{ name: 'Remove', go: removeApp }]} />{/if}
				{/snippet}
			</Row>

			{#if isProtected}
				<Row icon={LifeBuoy} title="Recovery codes" text="{factors.recoveryCodesLeft} left, for the day your phone is gone">
					{#snippet acts()}{@render small('New codes', newCodes)}{/snippet}
				</Row>
			{/if}

			{#each factors.links as l (l.id)}
				<Row icon={l.name === 'Google' ? GoogleMark : LinkIcon} title={l.name} text="{l.shown && `${l.shown}, `}in place of the password">
					{#snippet acts()}{@render small('Remove', () => removeLink(l), false, `Remove the link to ${l.name}`)}{/snippet}
				</Row>
			{/each}
			{#each factors.upstreams as u (u.id)}
				<Row icon={u.name === 'Google' ? GoogleMark : LinkIcon} title={u.name} text="Can open your account in place of the password">
					{#snippet acts()}{@render small(`Link ${u.name}`, () => link(u.id))}{/snippet}
				</Row>
			{/each}
		</ul>
	{/if}
</Section>

<PasswordDialog bind:open={password} save={(password) => change(() => factor.setPassword({ password }), 'Password saved')} />
<AppDialog bind:app save={(secret, code) => change(() => factor.addApp({ secret, code }), 'App added')} />
<RenameDialog
	bind:name={() => renaming?.name ?? null, (name) => name === null && (renaming = null)}
	title="Rename this passkey"
	text="So that you know which device it is on."
	save={(name) => change(() => factor.renamePasskey({ id: renaming!.id, name }), 'Name saved')}
/>
<RecoveryCodes bind:codes />
<Ask bind:question />
