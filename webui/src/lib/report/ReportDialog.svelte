<script lang="ts">
	// What is broken or missing goes to whoever runs idp (docu/reports.md). What
	// goes along is written in the dialog, word for word.
	import { page } from '$app/state';
	import { report as reports } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import FormField from '#lib/components/FormField.svelte';
	import { createForm } from '#lib/form.js';
	import { ReportKind } from '#lib/gen/idp/v1/report_pb.js';
	import { canCapture, capture, shrink } from './image.js';
	import { report } from './schema.js';

	let { open = $bindable() }: { open: boolean } = $props();

	const kinds = [
		{ id: 'bug', kind: ReportKind.BUG, name: 'Bug', ask: 'What did you do, what happened, and what did you expect?' },
		{ id: 'idea', kind: ReportKind.IDEA, name: 'Idea', ask: 'What would you like to have, and what for?' },
		{ id: 'question', kind: ReportKind.QUESTION, name: 'Question', ask: 'What would you like to know?' }
	] as const;

	const id = $props.id();
	let picture = $state.raw<Blob>();
	let preview = $state('');
	let problem = $state('');
	/** The dialog steps aside, or it would be all there is to see. */
	let capturing = $state(false);
	/** The number of the report that has been sent. */
	let sent = $state<number>();
	let files = $state<HTMLInputElement | null>(null);

	// A retry of the same report keeps its id, so that it arrives once.
	let requestId = '';
	let tried = '';

	// Without what follows a question mark: a link may open something there.
	const where = $derived({ page: page.url.pathname.slice(0, 500), browser: navigator.userAgent.slice(0, 500) });

	const { form, errors, submitting, enhance } = createForm(
		report,
		{ kind: 'bug', title: '', text: '', along: true },
		async ({ kind, title, text, along }) => {
			problem = '';
			const said = { kind: kinds.find((k) => k.id === kind)!.kind, title, text, ...(along ? where : {}) };
			const same = JSON.stringify([said, preview]);
			if (same !== tried) requestId = crypto.randomUUID();
			tried = same;
			const bytes = picture && new Uint8Array(await picture.arrayBuffer());
			sent = (await reports.submitReport({ ...said, requestId, picture: bytes })).number;
			show(undefined);
		},
		{ reset: true, failed: (message) => (problem = message) }
	);
	const kind = $derived(kinds.find((k) => k.id === $form.kind) ?? kinds[0]);

	function show(blob: Blob | undefined) {
		if (preview) URL.revokeObjectURL(preview);
		picture = blob;
		preview = blob ? URL.createObjectURL(blob) : '';
	}

	async function take(source: Blob | null | undefined) {
		problem = '';
		if (!source) return;
		try {
			show(await shrink(source));
		} catch {
			problem = 'This file cannot be used. Choose a PNG, JPEG or WebP picture.';
		}
	}

	async function shoot() {
		capturing = true;
		problem = '';
		try {
			await new Promise((done) => setTimeout(done, 250));
			await take(await capture());
		} catch {
			problem = 'The screenshot did not work. You can choose a picture instead.';
		} finally {
			capturing = false;
		}
	}

	function paste(e: ClipboardEvent) {
		const file = [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith('image/'));
		if (!file) return;
		e.preventDefault();
		void take(file);
	}
</script>

<Dialog.Root
	bind:open={
		() => open && !capturing,
		(wanted) => {
			if (!capturing) open = wanted;
		}
	}
	onOpenChangeComplete={(isOpen) => {
		// The next one starts afresh; what was typed and not sent stays.
		if (!isOpen && !capturing) sent = undefined;
	}}
>
	<Dialog.Content class="max-h-[90dvh] overflow-y-auto sm:max-w-lg" data-testid="report">
		<Dialog.Header>
			<Dialog.Title>{sent === undefined ? 'Report a problem' : 'Thank you'}</Dialog.Title>
			<Dialog.Description>
				{sent === undefined
					? 'Something is broken, missing or unclear? This goes to whoever runs this service.'
					: `Your report has the number #${sent}. If there is an answer, you get it by mail.`}
			</Dialog.Description>
		</Dialog.Header>

		{#if sent !== undefined}
			<Dialog.Footer><Button onclick={() => (open = false)}>Close</Button></Dialog.Footer>
		{:else}
			<form class="grid min-w-0 gap-4" method="POST" novalidate use:enhance onpaste={paste}>
				<div class="flex flex-wrap gap-2" role="group" aria-label="What is it?">
					{#each kinds as k (k.id)}
						<Button type="button" size="sm" variant={kind === k ? 'default' : 'outline'} aria-pressed={kind === k} onclick={() => ($form.kind = k.id)}>{k.name}</Button>
					{/each}
				</div>
				<FormField label="In one line" errors={$errors.title}>
					{#snippet children(attrs)}<Input type="text" name="title" bind:value={$form.title} {...attrs} />{/snippet}
				</FormField>
				<FormField label="Description" errors={$errors.text}>
					{#snippet children(attrs)}<Textarea class="max-h-60" rows={5} name="text" placeholder={kind.ask} bind:value={$form.text} {...attrs} />{/snippet}
				</FormField>

				<div class="grid gap-2">
					{#if preview}
						<img src={preview} alt="What you send along" class="max-h-40 w-fit max-w-full rounded-md border object-contain" />
						<Button type="button" size="sm" variant="outline" class="w-fit" onclick={() => show(undefined)}>Remove the picture</Button>
					{:else}
						<div class="flex flex-wrap items-center gap-2">
							{#if canCapture()}<Button type="button" size="sm" variant="outline" onclick={shoot}>Take a screenshot</Button>{/if}
							<Button type="button" size="sm" variant="outline" onclick={() => files?.click()}>Choose a picture</Button>
						</div>
						<p class="text-xs text-muted-foreground">Optional. Check that no code, key or address is on it that nobody else should see.</p>
					{/if}
					<input
						bind:this={files}
						type="file"
						accept="image/png,image/jpeg,image/webp"
						hidden
						onchange={(e) => {
							void take(e.currentTarget.files?.[0]);
							e.currentTarget.value = '';
						}}
					/>
				</div>

				<div class="grid gap-2 rounded-lg bg-muted p-3">
					<div class="flex items-center gap-2">
						<Checkbox id="{id}-along" bind:checked={$form.along} />
						<Label for="{id}-along">Send this along</Label>
					</div>
					<dl class={['grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs', !$form.along && 'line-through']}>
						<dt>Page</dt>
						<dd class="min-w-0 break-words">{where.page}</dd>
						<dt>Browser</dt>
						<dd class="min-w-0 break-words">{where.browser}</dd>
					</dl>
				</div>

				{#if problem}<p class="text-sm text-destructive" role="alert">{problem}</p>{/if}
				<Dialog.Footer>
					<Button type="button" variant="outline" onclick={() => (open = false)}>Cancel</Button>
					<Button type="submit" disabled={$submitting}>{$submitting ? 'Sending…' : 'Send'}</Button>
				</Dialog.Footer>
			</form>
		{/if}
	</Dialog.Content>
</Dialog.Root>
