// The command line of the backend, for what has no API.
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

export interface Backend {
	bin: string;
	args: string[];
	env: Record<string, string>;
}

/** Runs a command and returns what it says; throws what it complains about. */
export async function command({ bin, args, env }: Backend, ...words: string[]): Promise<string> {
	const run = promisify(execFile);
	const { stdout } = await run(bin, [...args, ...words], { env: { ...process.env, ...env } });
	return stdout;
}
