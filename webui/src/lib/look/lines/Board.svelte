<script lang="ts">
	// The numbers are stops of one line.
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
	import type { BoardProps } from '../way.js';

	let { name, host, good, title, text, figures }: BoardProps = $props();
</script>

<div class="l-hero">
	<div><div><h1>{name}</h1><p>{host}</p></div></div>
	<div class={['l-state', !good && 'todo']}>
		{#if good}<CircleCheck size={26} />{:else}<TriangleAlert size={26} />{/if}
		<p><b>{title}</b>{text}</p>
	</div>
	<ul class="l-figures">
		{#each figures as f (f.what)}<li><a href={f.href}><b>{f.n}</b><i></i><span>{f.what}</span></a></li>{/each}
	</ul>
</div>
