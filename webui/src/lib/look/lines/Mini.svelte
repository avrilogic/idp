<script lang="ts">
	import MiniForm from '../MiniForm.svelte';
</script>

<svg viewBox="0 0 180 110" aria-hidden="true">
	<path d="M-5 30H30L60 60V115M185 20H140L120 40V-5" fill="none" stroke="var(--rail)" stroke-width="4" />
	<g stroke="var(--primary)" stroke-width="5">
		<path d="M0 56H60" />
		<path d="M120 56H162" stroke-dasharray="4 4" />
		<circle cx="26" cy="56" r="6" stroke-width="4" fill="var(--card)" />
		<circle cx="162" cy="56" r="6" stroke-width="4" fill="var(--card)" />
	</g>
	<rect x="56" y="20" width="66" height="72" rx="7" fill="var(--card)" stroke="currentColor" stroke-width="1.2" stroke-opacity=".18" />
	<rect x="65" y="30" width="28" height="7" rx="3" fill="var(--foreground)" />
	<MiniForm x={65} y={47} width={48} />
</svg>
