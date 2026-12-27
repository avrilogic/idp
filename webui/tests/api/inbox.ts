// The operator's inbox for reports, as postgate answers. It keeps what comes in,
// and a test reads it at `/`.
import { createServer } from 'node:http';
import { listen } from './port.js';

export interface Arrived {
	key: string;
	[field: string]: unknown;
}

export async function startInbox(): Promise<{ url: string; key: string; stop: () => void }> {
	const key = 'pgk_of_the_tests';
	const reports: Arrived[] = [];
	const server = createServer(async (req, res) => {
		const say = (body: unknown, status = 200) => res.writeHead(status, { 'Content-Type': 'application/json' }).end(JSON.stringify(body));
		if (req.method === 'GET') return say(reports);
		let text = '';
		for await (const part of req) text += part;
		if (req.url === '/postgate.v1.ReportService/PullUpdates') return say({});
		const report = JSON.parse(text);
		if (report.title === 'Too much for today') return say({ code: 'resource_exhausted', message: 'the limit of the day' }, 429);
		const at = reports.findIndex((r) => r.requestId === report.requestId);
		if (at < 0) reports.push({ ...report, key: req.headers.authorization ?? '' });
		say({ ticketId: 'one', number: at < 0 ? reports.length : at + 1 });
	});
	const port = await listen(server);
	return { url: `http://127.0.0.1:${port}`, key, stop: () => server.close() };
}
