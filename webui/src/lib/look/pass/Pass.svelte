<script lang="ts">
	// The pass itself. What is not known yet is blank.
	import BadgeCheck from '@lucide/svelte/icons/badge-check';
	import Camera from '@lucide/svelte/icons/camera';
	import type { Snippet } from 'svelte';
	import Person from '../Person.svelte';
	import Mark from './Mark.svelte';
	import Rosette from './Rosette.svelte';

	let {
		name = '',
		email = '',
		confirmed = false,
		photo = '',
		facts = [],
		changePhoto,
		stub,
		children
	}: {
		name?: string;
		email?: string;
		confirmed?: boolean;
		photo?: string;
		facts?: [string, string][];
		/** With it, it is the pass of somebody who is signed in. */
		changePhoto?: () => unknown;
		stub: Snippet;
		/** Printed across the lower part. */
		children?: Snippet;
	} = $props();

	/** A long address breaks here first. */
	const at = $derived(email.indexOf('@'));
</script>

<div class="pass">
	<Rosette class="pass-print" />
	<div class="pass-main">
		<div class="pass-top"><Mark size={24} />idp</div>
		<div class="pass-id">
			<div class="pass-photo">
				<Person {photo} {name} size={84} />
				{#if changePhoto}
					<button type="button" aria-label={photo ? 'Change your photo' : 'Choose a photo'} onclick={() => changePhoto()}><Camera /></button>
				{/if}
			</div>
			<div>
				{#if name}<svelte:element this={changePhoto ? 'h1' : 'p'} class="pass-name">{name}</svelte:element>
				{:else}<span class="pass-blank" style="width: 72%; height: 16px; margin-bottom: 10px"></span>{/if}
				{#if email}<p class="pass-mail"><span>{email.slice(0, at)}<wbr />{email.slice(at)}</span>{#if confirmed}<BadgeCheck aria-label="confirmed" />{/if}</p>
				{:else}<span class="pass-blank" style="width: 52%"></span>{/if}
			</div>
		</div>
		{#if facts.length}
			<dl class="pass-facts">{#each facts as [what, value] (what)}<div><dt>{what}</dt><dd>{value}</dd></div>{/each}</dl>
		{/if}
	</div>
	<div class="pass-stub">{@render stub()}</div>
	{@render children?.()}
</div>
