<script lang="ts">
	// The pass of the service itself.
	import type { BoardProps } from '../way.js';
	import Mark from './Mark.svelte';
	import Rosette from './Rosette.svelte';
	import Seal from './Seal.svelte';

	let { name, host, good, title, text, figures }: BoardProps = $props();
</script>

<div class="pass pass-board">
	<Rosette class="pass-print" />
	<div class="pass-main">
		<div class="pass-top"><Mark size={24} />{name}</div>
		<div class="pass-said">
			<h1 class="pass-name">{title}</h1>
			<p>{text}</p>
		</div>
		<ul class="pass-facts">
			{#each figures as f (f.what)}<li><a href={f.href}><b>{f.n}</b> <small>{f.what}</small></a></li>{/each}
		</ul>
	</div>
	<div class="pass-stub">
		<Seal />
		<div><small>{#each host.split('.') as part, i (i)}{#if i}<wbr />.{/if}{part}{/each}</small><span class="pass-big">{good ? 'In order' : 'Needs a look'}</span></div>
	</div>
</div>
