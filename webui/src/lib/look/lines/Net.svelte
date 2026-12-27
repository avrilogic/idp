<script lang="ts">
	// The rest of the net, faint behind the page.
	const paths = [
		'M-20 160H210l130 130v230l150 150H820',
		'M180 820V640l220-220V-20',
		'M1300 620H1080L900 440V210L1070 40V-20',
		'M480 820V700l110-110h300l150-150h260',
		'M620-20v110l90 90h380l210 210'
	];
	const stops = [
		[210, 160],
		[340, 520],
		[490, 670],
		[180, 640],
		[400, 200],
		[1080, 620],
		[900, 210],
		[1040, 440],
		[710, 180],
		[1090, 180],
		[820, 670]
	];
</script>

<svg class="l-net" viewBox="0 0 1280 800" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
	{#each paths as d (d)}<path {d} />{/each}
	{#each stops as [cx, cy] (`${cx} ${cy}`)}<circle {cx} {cy} r="11" />{/each}
</svg>
