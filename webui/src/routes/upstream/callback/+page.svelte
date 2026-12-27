<script lang="ts">
	// Here the browser comes back from another service, e.g. Google, with a code
	// that says who sits there. What it went for, trip.ts knows.
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { arrive } from '#lib/account/arrive.js';
	import SignInForm from '#lib/account/SignInForm.svelte';
	import StrangerForm from '#lib/account/StrangerForm.svelte';
	import { waitingProgram } from '#lib/account/goal.js';
	import { TRIPS, unpack, type Answer, type Trip } from '#lib/account/trip.js';
	import { errorText, factor, signIn } from '#lib/api.js';
	import Door from '#lib/look/Door.svelte';
	import type { Program } from '#lib/look/way.js';
	import type { Stranger } from '#lib/gen/idp/v1/signin_pb.js';

	let trip = $state<Trip>({ for: 'sign in' });
	let attempt = $state('');
	let error = $state('');
	let missing = $state<Answer['missing']>();
	let stranger = $state<Stranger>();
	let goal = $state<Program | null>(null);

	const nobody = 'This account is not linked to yours. Take the one you linked, or another way.';

	function tell(answer: Omit<Answer, 'attempt'>) {
		const channel = new BroadcastChannel(TRIPS);
		channel.postMessage({ attempt, ...answer } satisfies Answer);
		channel.close();
		window.close();
	}

	onMount(async () => {
		const { searchParams } = page.url;
		const code = searchParams.get('code') ?? '';
		attempt = searchParams.get('state') ?? '';
		trip = unpack(attempt);
		try {
			if (!code) {
				const stopped = searchParams.get('error') === 'access_denied';
				throw new Error(stopped ? 'You stopped there. Nothing was changed.' : 'This sign-in did not work. Please try again.');
			}
			if (trip.for === 'link') {
				await factor.addLink({ question: attempt, code });
				toast.success('Linked');
				return await goto('/account');
			}
			const answer = await signIn.tryUpstream({ attempt, code });
			if (trip.for === 'confirm') tell(answer.stranger ? { error: nobody } : { missing: answer.missing });
			else if (answer.missing || answer.stranger) {
				goal = await waitingProgram(trip.search ?? '');
				({ missing, stranger } = answer);
			} else await arrive(trip.search);
		} catch (err) {
			error = errorText(err);
			if (trip.for === 'confirm') tell({ error });
		}
	});

	const home = $derived(trip.for === 'link' ? '/account' : `/signin${trip.search ?? ''}`);
	const text = $derived(
		stranger
			? `No account here is linked to ${stranger.email || stranger.name || 'this one'}.`
			: missing && 'Your account asks for more than one proof.'
	);
	const title = $derived(stranger ? 'You are new here' : missing ? 'One more step' : error ? 'That did not work' : 'One moment');
</script>

<Door {title} {text} {error} {goal} moment={stranger ? 'name' : missing && 'signin'} person={{ email: stranger?.email, confirmed: !!stranger, name: stranger?.name }}>
	{#if missing}
		<SignInForm begun={{ attempt, missing }} done={() => arrive(trip.search)} />
	{:else if stranger}
		<StrangerForm {attempt} {stranger} invitation={trip.invitation} done={() => arrive(trip.search)} />
	{/if}
	{#if error || missing || stranger}
		<p class="door-foot"><a href={home}>{trip.for === 'link' ? 'Back to your account' : 'To the sign-in page'}</a></p>
	{/if}
</Door>
