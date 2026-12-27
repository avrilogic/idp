// Accounts with a passkey, and administrators.
import { ConnectError, type CallOptions } from '@connectrpc/connect';
import { expect, inject } from 'vitest';
import { Browser, idp, newPerson } from './client.js';
import { Device } from './device.js';

// A passkey belongs to a name, and an address like 127.0.0.1 is none.
export const site = inject('otherUrl');

/** Adds a passkey and returns the recovery codes, if there are new ones. */
export async function addPasskey(b: Browser, device: Device, name = 'Phone') {
	const { question, options } = await b.factor.askNewPasskey({});
	return (await b.factor.addPasskey({ question, answer: device.create(options), name })).recoveryCodes;
}

/** Signs in with a passkey alone. */
export async function touch(b: Browser, device: Device, odd = {}) {
	const { attempt } = await b.signIn.beginAttempt({});
	const { options } = await b.signIn.askPasskey({ attempt });
	const answer = device.get(options, odd);
	await b.signIn.tryPasskey({ attempt, answer });
	return { attempt, answer };
}

/** Somebody with a passkey, signed in with it. */
export async function withPasskey(url = site, part = {}) {
	const { browser, ...who } = await newPerson(url, part);
	const device = new Device(url);
	const codes = await addPasskey(browser, device);
	await touch(browser, device);
	return { browser, device, codes, ...who };
}

/** Expects the call to want a proof that it is them, not to be forbidden. */
export async function wantsProof(call: Promise<unknown>) {
	const err = await call.then(
		() => undefined,
		(e) => ConnectError.from(e)
	);
	expect(err?.metadata.get('idp-confirm'), err?.message ?? 'the call went through').toBe('yes');
}

/** An administrator, signed in with a passkey. */
export async function newAdmin(url = site, part = {}) {
	const who = await withPasskey(url, part);
	await idp('account give-admin', { email: who.email }, url);
	const { browser: b, device } = who;

	/** The number under which a call wants to be confirmed. */
	async function asked(call: (how: CallOptions) => Promise<unknown>, how: CallOptions = {}) {
		const err = await call(how).then(
			() => undefined,
			(e) => ConnectError.from(e)
		);
		const act = err?.metadata.get('idp-act');
		expect(act, err?.message ?? 'the call went through').toBeTruthy();
		return act!;
	}
	async function confirm(act: string) {
		const { options } = await b.factor.askAct({ act });
		await b.factor.confirmAct({ act, proof: { case: 'answer', value: device.get(options) } });
		return { headers: { 'idp-act': act } };
	}
	/** Makes a call that has to be confirmed for itself. */
	const act = async <T>(call: (how: CallOptions) => Promise<T>) => call(await confirm(await asked(call)));
	return { ...who, asked, confirm, act };
}
