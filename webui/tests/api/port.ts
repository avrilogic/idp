// A port for the servers of the tests.
import type { Server } from 'node:http';
import type { AddressInfo } from 'node:net';

/**
 * Listens on a free port that a browser opens. Chrome refuses some, the highest
 * of them 10080, and a system may hand out any from 1024 on.
 */
export async function listen(server: Server): Promise<number> {
	for (;;) {
		await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
		const { port } = server.address() as AddressInfo;
		if (port > 10080) return port;
		await new Promise((done) => server.close(done));
	}
}
