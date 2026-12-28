// Who is signed in where, and what ends with it (US5).
import { Code } from '@connectrpc/connect';
import { createRemoteJWKSet, jwtVerify } from 'jose';
import { expect, inject, it, vi } from 'vitest';
import { idp, mailsTo, newPerson, NEW_BROWSER, refused, signedIn } from './client.js';
import { learned, program } from './program.js';

const url = inject('url');

it('shows the programs below each browser and ends any of it', async () => {
	const { browser: here, ...who } = await newPerson();
	const tablet = await signedIn(who);
	const [wiki, cloud, photos] = await Promise.all(['Wiki', 'Cloud', 'Photos'].map((name) => program({ name, everybody: true }, { outs: [] })));
	await wiki!.login(here);
	await wiki!.login(here);
	await cloud!.login(here);
	await photos!.login(tablet);
	const at = learned(await wiki!.login(tablet));

	const { sessions } = await here.me.listSessions({});
	const mine = sessions.find((s) => s.current)!.id;
	const other = sessions.find((s) => !s.current)!.id;
	const below = async (id: string) => {
		const { visits } = await here.visit.listVisits({});
		return visits.filter((v) => v.sessionId === id).map((v) => v.programName);
	};
	expect(await below(mine)).toEqual(['Cloud', 'Wiki']);
	expect(await below(other)).toEqual(['Wiki', 'Photos']);

	// One program below one browser.
	await here.visit.endVisit({ sessionId: other, programId: wiki!.id });
	expect(await below(other)).toEqual(['Photos']);
	expect(await below(mine)).toEqual(['Cloud', 'Wiki']);
	await vi.waitFor(() => expect(wiki!.heard).toHaveLength(1));
	const keys = createRemoteJWKSet(new URL(`${url}/oauth/keys`));
	const { payload } = await jwtVerify(wiki!.heard[0]!, keys, { issuer: url, audience: wiki!.id, typ: 'logout+jwt', maxTokenAge: 60 });
	expect(payload).toMatchObject({
		sub: at.claims.sub,
		sid: at.claims.sid,
		jti: expect.any(String),
		events: { 'http://schemas.openid.net/event/backchannel-logout': {} }
	});
	expect(payload).not.toHaveProperty('nonce');
	await refused(here.visit.endVisit({ sessionId: other, programId: wiki!.id }), Code.NotFound);

	// Not those of somebody else.
	const stranger = (await newPerson()).browser;
	expect((await stranger.visit.listVisits({})).visits).toEqual([]);
	await refused(stranger.visit.endVisit({ sessionId: mine, programId: wiki!.id }), Code.NotFound);

	// Everywhere but here: the tablet has to sign in again, at idp too.
	await here.me.endOtherSessions({});
	await vi.waitFor(() => expect(photos!.heard).toHaveLength(1));
	expect((await photos!.login(tablet)).url.pathname).toBe('/signin');
	expect(await below(mine)).toEqual(['Cloud', 'Wiki']);
	expect(cloud!.heard).toEqual([]);

	// Two sign-ins at the same program are two sessions there.
	await idp('account suspend', { email: who.email });
	await vi.waitFor(() => expect([wiki!.heard.length, cloud!.heard.length]).toEqual([3, 1]));
});

it('tells a program again that does not take it (FR-049)', { timeout: 15_000 }, async () => {
	const { browser } = await newPerson();
	const p = await program({ name: 'Slow', everybody: true }, { outs: [503, 400] });
	await p.login(browser);
	await browser.signIn.signOut({});
	await vi.waitFor(() => expect(p.heard).toHaveLength(3), { timeout: 12_000 });
	expect(new Set(p.heard).size).toBe(3);
});

it('tells it as well when the program is removed (FR-050)', async () => {
	const { browser } = await newPerson();
	const p = await program({ name: 'Old', everybody: true }, { outs: [] });
	await p.login(browser);
	await idp('client remove', { id: p.id });
	await vi.waitFor(() => expect(p.heard).toHaveLength(1));
	expect((await browser.visit.listVisits({})).visits).toEqual([]);
});

it('writes when a browser signs in that the account has not seen (FR-037)', async () => {
	const { browser, ...who } = await newPerson();
	const about = `subject:"${NEW_BROWSER}"`;
	const phone = await signedIn(who);
	const [mail, ...more] = await mailsTo(who.email, 1, about);
	expect(more).toEqual([]);
	expect(mail!.Text).toContain(phone.headers['X-Forwarded-For']);
	expect(mail!.Text).toContain(`${url}/account#browsers`);
	expect(mail!.Text).toMatch(/\d+ [A-Z][a-z]+ \d{4}, \d\d:\d\d UTC/);

	// Known from now on, and so is the first one.
	await phone.enter(who);
	await browser.enter(who);
	await signedIn(who);
	expect(await mailsTo(who.email, 2, about)).toHaveLength(2);
});
