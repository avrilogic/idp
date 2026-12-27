<script lang="ts">
	// The address, for people who look whether they are at the right place.
	import Lock from '@lucide/svelte/icons/lock';

	let { tenant = '' }: { tenant?: string } = $props();
</script>

<p class="host"><Lock size={15} /><span>{tenant || 'This page'} is always at <strong>{location.host}</strong></span></p>
