import { Code } from '@connectrpc/connect';
import { expect, inject, it } from 'vitest';
import { ReportKind } from '../../src/lib/gen/idp/v1/report_pb.js';
import { Browser, newPerson, refused } from './client.js';
import type { Arrived } from './inbox.js';

const arrived = async (title: string) => {
	const all = (await (await fetch(inject('inbox'))).json()) as Arrived[];
	return all.filter((r) => r.title === title);
};
const report = (title: string) => ({ requestId: crypto.randomUUID(), kind: ReportKind.BUG, title, text: 'It does.', page: '/account', browser: 'Browser 1' });

it('passes on what somebody reports, and tells the inbox no name (014, US1)', async () => {
	const { browser, email } = await newPerson();
	const { me } = await browser.me.getMe({});
	expect(me!.mayReport).toBe(true);
	const title = `Broken ${crypto.randomUUID()}`;
	const picture = new Uint8Array([0xff, 0xd8, 0xff, 1, 2, 3]);
	const what = { ...report(title), picture };
	const { number } = await browser.report.submitReport(what);
	expect(number).toBeGreaterThan(0);
	// A retry arrives once.
	expect((await browser.report.submitReport(what)).number).toBe(number);

	const [found, ...more] = await arrived(title);
	expect(more).toEqual([]);
	expect(found).toMatchObject({ key: 'Bearer pgk_of_the_tests', kind: 'KIND_BUG', source: 'SOURCE_PERSON', text: 'It does.', page: '/account' });
	expect(found!.screenshot).toBe(Buffer.from(picture).toString('base64'));
	expect((found!.reporter as { ref: string }).ref).toMatch(new RegExp(`/${me!.id}$`));
	expect(JSON.stringify(found)).not.toContain(email);
});

it('refuses what does not belong into a report, and too many (014, US1)', async () => {
	await refused(new Browser().report.submitReport(report('Nobody')), Code.Unauthenticated);
	const { browser } = await newPerson();
	const send = (change: object) => browser.report.submitReport({ ...report('Fine'), ...change });
	expect(await refused(send({ title: ' ' }), Code.InvalidArgument)).toContain('title');
	expect(await refused(send({ kind: ReportKind.UNSPECIFIED }), Code.InvalidArgument)).toContain('a bug, an idea or a question');
	// A link that opens something stays here (T60).
	expect(await refused(send({ page: '/recover?link=secret' }), Code.InvalidArgument)).toContain('question mark');
	expect(await refused(send({ title: 'Too much for today' }), Code.FailedPrecondition)).toContain('try again');
	for (let i = 0; i < 9; i++) await send({});
	expect(await refused(send({}), Code.ResourceExhausted)).toContain('10 an hour');
});
