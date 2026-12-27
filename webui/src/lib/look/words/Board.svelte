<script lang="ts">
	// The state of the service in whole sentences; what is marked leads there.
	import type { BoardProps } from '../way.js';

	let { name, host, good, title, text, figures }: BoardProps = $props();
</script>

<section class="w-hero w-board">
	<div>
		<h1>{title}.</h1>
		<p class="said">
			{text} At <b>{host}</b>, {name} knows
			{#each figures as f, i (f.what)}{i === 0 ? '' : i === figures.length - 1 ? ' and ' : ', '}<a class="marked" href={f.href}>{f.n} {f.what}</a>{/each}.
		</p>
	</div>
	<div class="figure" aria-hidden="true"><span class="body"></span><span class={['head', !good && 'open']}></span></div>
</section>
