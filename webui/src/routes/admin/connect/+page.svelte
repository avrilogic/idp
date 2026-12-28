<script lang="ts">
	// A program asks to be connected and shows a code. Whoever types it here, or
	// comes by the program's link, sees which one it is and says yes or no
	// (specs/012-pairing, US5). Its address stands above its name: the name is
	// only what it says (T47).
	import { Code, ConnectError } from '@connectrpc/connect';
	import { useSearchParams } from 'runed/kit';
	import { toast } from 'svelte-sonner';
	import * as v from 'valibot';
	import { goto } from '$app/navigation';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { elsewhere } from '#lib/admin/effect.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { askingCode, askingName, codeText } from '#lib/admin/schema.js';
	import { errorText, pairing, program, rights } from '#lib/api.js';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { createForm } from '#lib/form.js';
	import { when } from '#lib/format.js';
	import type { Asking } from '#lib/gen/idp/v1/pairing_pb.js';
	import Section from '#lib/look/Section.svelte';

	const params = useSearchParams(v.object({ code: v.optional(v.fallback(v.string(), ''), '') }), { pushHistory: false, noScroll: true });
	const loaded = new Loaded(async () => {
		const none = { asking: null, there: [], wrong: '' };
		if (!params.code) return none;
		try {
			const [{ asking, programIds }, { programs }] = await Promise.all([pairing.lookAtCode({ code: params.code }), program.listPrograms({})]);
			const may = await Promise.all(programIds.map((id) => rights.getHolderRights({ who: { case: 'programId', value: id } })));
			const there = programIds.map((id, i) => ({ id, name: programs.find((p) => p.id === id)?.settings?.name ?? id, may: may[i]!.programs }));
			return { asking: asking!, there, wrong: '' };
		} catch (err) {
			if (ConnectError.from(err).code !== Code.NotFound) throw err;
			return { ...none, wrong: errorText(err) };
		}
	});

	const typed = createForm(askingCode, { code: params.code }, async ({ code }) => {
		params.code = code;
		await loaded.load();
	});
	const { form: typedForm, errors: typedErrors, submitting: looking, enhance: look } = typed;

	async function connect(asking: Asking, name: string, renews?: { id: string; name: string }) {
		const what = renews ? `Connect ${renews.name} anew, at ${asking.host}` : `Connect ${name || asking.name} at ${asking.host}`;
		const { programId } = await confirm.around((how) => pairing.approve({ code: params.code, name, renews: renews?.id ?? '' }, how), what);
		toast.success(renews ? `${renews.name} is connected anew` : 'It is connected. Now say who may use it.');
		await goto(`/admin/programs/${encodeURIComponent(programId)}`);
	}
	const { form, errors, submitting, enhance } = createForm(askingName, { name: '' }, ({ name }) => connect(loaded.value!.asking!, name));

	async function anew(asking: Asking, renews: { id: string; name: string }) {
		try {
			await connect(asking, '', renews);
		} catch (err) {
			toast.error(errorText(err));
			await loaded.load();
		}
	}
	async function refuse({ id }: Asking) {
		loaded.busy = true;
		try {
			await confirm.around(() => pairing.refuse({ id }));
			toast.success('Refused. The program hears it and stops asking.');
			await goto('/admin/programs');
		} catch (err) {
			toast.error(errorText(err));
			await loaded.load();
		} finally {
			loaded.busy = false;
		}
	}
</script>

{#snippet row(label: string, value: string, more = '')}
	<div class="py-1.5 sm:flex sm:gap-3">
		<dt class="shrink-0 text-sm text-muted-foreground sm:w-28">{label}</dt>
		<dd class="min-w-0 text-sm break-words">{value}{#if more}<small class="block text-muted-foreground">{more}</small>{/if}</dd>
	</div>
{/snippet}

<Page title="Connect a program" text="A program that asks shows a code. With it you see which one it is." {loaded} back={{ href: '/admin/programs', text: 'Programs' }}>
	{#snippet children({ asking, there, wrong })}
		{#if asking}
			<Section id="asking" title="It asks to be connected">
				<div class="grid max-w-2xl gap-5">
					<div>
						<p class="text-sm text-muted-foreground">The program at</p>
						<p class="text-2xl font-semibold break-all sm:text-3xl">{asking.host}</p>
					</div>
					<dl class="divide-y">
						{@render row('Calls itself', asking.name, 'As it says itself. Nobody has checked it.')}
						{#if asking.software}{@render row('Software', `${asking.software} ${asking.softwareVersion}`)}{/if}
						{@render row('Asks from', asking.from)}
						{@render row('Since', when(asking.askedAt), `Without an answer it is over ${when(asking.endsAt)}.`)}
					</dl>
					<p class="text-sm">
						Say yes only if you opened the program at this address yourself, and it shows the code
						<b class="font-mono whitespace-nowrap">{codeText(params.code)}</b> there. Once people may use it, their names and addresses go there.
					</p>
					{#if there.length}
						<div class="grid gap-3">
							<p class="text-sm">
								At this address there is already {there.map((p) => p.name).join(', ')}. Connected anew, it goes on with a new key: what it proved itself with
								before does not count any more. Who may use it, and all roles, stay.
							</p>
							{#each there.filter((p) => p.may.length) as p (p.id)}
								<p class="text-sm"><b>The program at this address gets this, too:</b> {p.name} is {elsewhere(p.may)}.</p>
							{/each}
							<div class="flex flex-wrap gap-2">
								{#each there as p (p.id)}<Button disabled={loaded.busy} onclick={() => anew(asking, p)}>Connect {p.name} anew</Button>{/each}
								<Button variant="outline" disabled={loaded.busy} onclick={() => refuse(asking)}>Refuse</Button>
							</div>
						</div>
					{:else}
						<form class="grid gap-5" method="POST" novalidate use:enhance>
							<FormField label="Name" errors={$errors.name}>
								{#snippet children(attrs)}
									<Input type="text" name="program" placeholder={asking.name} bind:value={$form.name} {...attrs} />
									<p class="text-xs text-muted-foreground">Can stay empty: then it is called as it calls itself.</p>
								{/snippet}
							</FormField>
							<div class="flex flex-wrap gap-2">
								<Button type="submit" disabled={$submitting || loaded.busy}>{$submitting ? 'Connecting…' : 'Connect'}</Button>
								<Button variant="outline" disabled={$submitting || loaded.busy} onclick={() => refuse(asking)}>Refuse</Button>
							</div>
						</form>
					{/if}
				</div>
			</Section>
		{:else}
			<Section id="code" title="Its code" text="It stands on the program’s own page for administrators, and in its log.">
				<form class="grid max-w-md gap-5" method="POST" novalidate use:look>
					<FormField label="Code" errors={$typedErrors.code ?? (wrong ? [wrong] : undefined)}>
						{#snippet children(attrs)}
							<Input type="text" name="asking" class="font-mono uppercase" placeholder="WDJB-MJHT" maxlength={20} bind:value={$typedForm.code} {...attrs} />
						{/snippet}
					</FormField>
					<Button class="justify-self-start" type="submit" disabled={$looking}>{$looking ? 'Looking…' : 'Go on'}</Button>
				</form>
			</Section>
		{/if}
	{/snippet}
</Page>
