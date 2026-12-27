<script lang="ts">
	// The eight digits out of a mail: one plain field that looks like eight. It
	// lies over the painted digits and takes everything a field can take: typing,
	// pasting, and what a phone offers above its keyboard.
	import { noFill } from '#lib/no-fill.js';

	const LENGTH = 8;

	let {
		value = $bindable(''),
		...attrs
	}: { value?: string; id?: string; 'aria-invalid'?: true; 'aria-describedby'?: string } = $props();

	let field = $state<HTMLInputElement>();
	/** Where the next digit goes, while the field is in use. */
	let at = $state<number | null>(null);
	const digits = (text: string) => text.replace(/\D/g, '');

	function change(e: InputEvent & { currentTarget: HTMLInputElement }) {
		// A whole code takes the place of what is there, wherever the cursor is.
		const came = digits(e.data ?? '');
		value = came.length === LENGTH ? came : digits(e.currentTarget.value).slice(0, LENGTH);
		if (e.currentTarget.value !== value) e.currentTarget.value = value;
		look();
	}
	const look = () => (at = field && document.activeElement === field ? Math.min(field.selectionStart ?? 0, LENGTH - 1) : null);
</script>

<svelte:document onselectionchange={look} />

<div class="code">
	{#each { length: LENGTH }, i (i)}
		{#if i === LENGTH / 2}<i aria-hidden="true"></i>{/if}
		<b class:here={at === i} aria-hidden="true">{value[i] ?? ''}</b>
	{/each}
	<input
		bind:this={field}
		{...noFill({ autocomplete: 'one-time-code' })}
		name="code"
		inputmode="numeric"
		{value}
		oninput={(e) => change(e as typeof e & InputEvent)}
		onfocus={look}
		onblur={() => (at = null)}
		{...attrs}
	/>
</div>
