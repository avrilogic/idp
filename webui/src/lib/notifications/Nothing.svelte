<script lang="ts">
	import Logo from '#lib/look/Logo.svelte';

	let { title = 'Nothing new', text = 'When something happens to your account, it stands here, and what is urgent also comes by mail.' }: { title?: string; text?: string } =
		$props();
</script>

<div class="nothing">
	<span aria-hidden="true"><Logo size={64} /></span>
	<h3>{title}</h3>
	<p>{text}</p>
</div>
