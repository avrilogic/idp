<script lang="ts">
	import MiniForm from '../MiniForm.svelte';
</script>

<svg viewBox="0 0 180 110" aria-hidden="true">
	<rect x="5" y="5" width="92" height="100" rx="8" fill="var(--tint)" />
	<rect x="14" y="34" width="74" height="42" rx="6" fill="var(--pass)" />
	<g fill="var(--pass-ink)">
		<rect x="20" y="45" width="12" height="12" rx="3" opacity=".5" />
		<rect x="36" y="46" width="22" height="4" rx="2" opacity=".7" />
		<rect x="36" y="53" width="15" height="3" rx="1.5" opacity=".4" />
	</g>
	<path d="M69 34v42" stroke="var(--pass-ink)" stroke-dasharray="2 2" opacity=".6" />
	<rect x="115" y="28" width="34" height="7" rx="3" fill="var(--foreground)" />
	<MiniForm x={115} y={46} width={50} />
</svg>
