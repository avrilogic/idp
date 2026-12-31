<script lang="ts">
	import { mail, settings, upstream } from '#lib/api.js';
	import { confirm } from '#lib/account/confirm.svelte.js';
	import { Loaded } from '#lib/admin/loaded.svelte.js';
	import Page from '#lib/admin/Page.svelte';
	import { gathering, tenant, testMail } from '#lib/admin/schema.js';
	import UpstreamCard from '#lib/admin/UpstreamCard.svelte';
	import Choose from '#lib/components/Choose.svelte';
	import FormField from '#lib/components/FormField.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { createForm } from '#lib/form.js';
	import Section from '#lib/look/Section.svelte';
	import { session } from '#lib/session.svelte.js';
	import { toast } from 'svelte-sonner';

	const loaded = new Loaded(async () => {
		const [found, server, others] = await Promise.all([
			settings.getSettings({}),
			mail.getMailSettings({}),
			upstream.listUpstreams({})
		]);
		const { name, openSignUp, programsMayAsk, gatherMinutes } = found.settings!;
		reset({ newState: { name, openSignUp, programsMayAsk, gatherMinutes: String(gatherMinutes) } });
		return { ...found, mail: server, others };
	});
	const { form, errors, submitting, enhance, reset } = createForm(tenant, { name: '', openSignUp: false, programsMayAsk: false, gatherMinutes: '0' }, (values) =>
		loaded.save(() => settings.changeSettings({ settings: { ...values, gatherMinutes: Number(values.gatherMinutes) } }), 'Settings saved')
	);
	const test = createForm(testMail, { to: session.me?.email ?? '' }, async ({ to }) => {
		await confirm.around(() => mail.sendTestMail({ to }));
		toast.success(`The mail server took a mail to ${to}`);
	});
	const { form: testForm, errors: testErrors, submitting: testing, enhance: testEnhance } = test;
</script>

<Page title="Settings" text="For everybody who signs in here." {loaded}>
	{#snippet children(value)}
		<div class="two">
			<div>
				<Section
					id="service"
					title="This service"
					text="People find it at {value.host}{value.internalHost && `, programs beside it also at ${value.internalHost}`}. That is set on the command line."
				>
					<form class="grid gap-4" method="POST" novalidate use:enhance>
						<FormField label="Name" errors={$errors.name}>
							{#snippet children(attrs)}
								<Input type="text" name="service" bind:value={$form.name} {...attrs} />
							{/snippet}
						</FormField>
						<div class="flex items-start gap-2">
							<Checkbox id="open" bind:checked={$form.openSignUp} />
							<div class="grid gap-1">
								<Label for="open">Anybody may open an account</Label>
								<p class="text-sm text-muted-foreground">
									Otherwise only people you invite. Which programs a new account may use, the programs say.
								</p>
							</div>
						</div>
						<div class="flex items-start gap-2">
							<Checkbox id="ask" bind:checked={$form.programsMayAsk} />
							<div class="grid gap-1">
								<Label for="ask">Programs may ask to be connected</Label>
								<p class="text-sm text-muted-foreground">
									They show a code, and nothing happens until an administrator types it here. Otherwise only with a line that was made for one program.
								</p>
							</div>
						</div>
						<FormField label="Mails about changes in an account" errors={$errors.gatherMinutes}>
							{#snippet children(attrs)}
								<Choose class="w-full" options={gathering($form.gatherMinutes)} bind:value={$form.gatherMinutes} {...attrs} />
								<p class="text-sm text-muted-foreground">
									Whoever changes several things in a row gets one mail about all of them, after 15 minutes at the latest. Codes, and news that somebody signed in, never wait.
								</p>
							{/snippet}
						</FormField>
						<Button type="submit" class="justify-self-start" size="sm" disabled={$submitting}>Save</Button>
					</form>
				</Section>
				<Section id="mail" title="Mail">
					{#snippet text()}
						{#if value.mail.server}
							Goes out through {value.mail.server} as {value.mail.from}. That is set where idp runs.
						{:else}
							No mail server is set, so nobody can be invited, and nobody finds the way back into their account by themselves.
						{/if}
					{/snippet}
					{#if value.mail.server}
						<form class="flex items-end gap-2" method="POST" novalidate use:testEnhance>
							<FormField label="Send a test mail to" errors={$testErrors.to} class="grow">
								{#snippet children(attrs)}
									<Input type="email" name="test-mail" bind:value={$testForm.to} {...attrs} />
								{/snippet}
							</FormField>
							<Button type="submit" variant="outline" disabled={$testing}>{$testing ? 'Sending…' : 'Send'}</Button>
						</form>
					{/if}
				</Section>
			</div>
			<div>
				{#each value.others.upstreams as u (u.issuer)}
					<UpstreamCard upstream={u} redirect={value.others.redirect} {loaded} />
				{/each}
			</div>
		</div>
	{/snippet}
</Page>
