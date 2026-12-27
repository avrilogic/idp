// What the pages show of people and programs (specs/010-looks).
import { timestampMs } from '@bufbuild/protobuf/wkt';
import { Code } from '@connectrpc/connect';
import { expect, it } from 'vitest';
import { Browser, newAccount, newPerson, refused } from './client.js';
import { Proof } from '../../src/lib/gen/idp/v1/program_pb.js';
import { learned, program } from './program.js';
import { newAdmin } from './protected.js';

const PNG = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);

it('tells who waits, to the browser that was sent only (FR-1001)', async () => {
	const p = await program({ name: 'Wiki', everybody: true });
	const b = new Browser();
	const next = (await p.login(b)).url.searchParams.get('next')!;
	const request = new URL(next, b.url).searchParams.get('request_uri')!;
	const asks = (b: Browser, what = request) => b.visit.lookAtRequest({ request: what });
	expect(await asks(b)).toMatchObject({ programName: 'Wiki', programId: p.id, programIcon: '' });
	// Another one learns nothing, and takes nothing away.
	const other = new Browser();
	await refused(asks(other), Code.NotFound);
	await other.signIn.beginAttempt({});
	await refused(asks(other), Code.NotFound);
	for (const made of ['', 'x', `${request}x`]) await refused(asks(b, made), Code.NotFound);

	await b.enter(await newAccount());
	expect((await asks(b)).programName).toBe('Wiki');
	learned(await b.open(next));
	await refused(asks(b), Code.NotFound);
});

it('lets people change their name, and programs hear it (FR-1003)', async () => {
	const { browser: b, ...who } = await newPerson();
	const p = await program({ everybody: true });
	await b.me.setName({ name: '  Ada L. ' });
	const { me } = await b.me.getMe({});
	expect(me).toMatchObject({ name: 'Ada L.', email: who.email });
	expect(Math.abs(Date.now() - timestampMs(me!.createdAt!))).toBeLessThan(60_000);
	expect(learned(await p.login(b)).claims.name).toBe('Ada L.');
	for (const name of [' ', 'x'.repeat(81)]) await refused(b.me.setName({ name }), Code.InvalidArgument);
	await refused(new Browser().me.setName({ name: 'Eve' }), Code.Unauthenticated);
});

it('keeps a photo for its owner (FR-1003)', async () => {
	const { browser: b } = await newPerson();
	const photo = async (b: Browser) => [...(await b.me.getPhoto({})).photo];
	expect(await photo(b)).toEqual([]);
	await b.me.setPhoto({ photo: PNG });
	expect(await photo(b)).toEqual([...PNG]);
	expect(await photo((await newPerson()).browser)).toEqual([]);
	const svg = new TextEncoder().encode('<svg onload="alert(1)"/>');
	await refused(b.me.setPhoto({ photo: svg }), Code.InvalidArgument);
	const big = new Uint8Array(200_001);
	big.set(PNG);
	await refused(b.me.setPhoto({ photo: big }), Code.InvalidArgument);
	expect(await photo(b)).toEqual([...PNG]);
	await b.me.setPhoto({});
	expect(await photo(b)).toEqual([]);
	await refused(new Browser().me.getPhoto({}), Code.Unauthenticated);
	const { entries } = await b.log.listOwnEntries({});
	expect(entries.slice(0, 2).map((e) => e.action)).toEqual(['account.remove_photo', 'account.set_photo']);
});

it('shows programs by their name and icon (FR-1004, FR-1005)', async () => {
	const { browser: b, act } = await newAdmin();
	const id = `p-${crypto.randomUUID()}`;
	const settings = { name: 'Photos', redirects: ['https://a.test/back'], icon: 'image' };
	const add = (icon: string) => (how: object) => b.program.addProgram({ id, proof: Proof.SECRET, settings: { ...settings, icon } }, how);
	const read = async () => (await b.program.listPrograms({})).programs.find((p) => p.id === id)?.settings;
	await refused(act(add('<img>')), Code.InvalidArgument);
	await act(add('image'));
	expect(await read()).toMatchObject({ icon: 'image' });
	const { entries } = await b.log.listEntries({ action: 'client.' });
	expect(entries.find((e) => e.object === `client:${id}`)?.programName).toBe('Photos');
});

it('names the program in the log of who signed in there (FR-1005)', async () => {
	const { browser: b } = await newPerson();
	learned(await (await program({ name: 'Wiki', everybody: true })).login(b));
	const { entries } = await b.log.listOwnEntries({});
	expect(entries.find((e) => e.action === 'service_session.start')?.programName).toBe('Wiki');
	expect((await b.visit.listVisits({})).visits).toMatchObject([{ programName: 'Wiki', programIcon: '' }]);
});
