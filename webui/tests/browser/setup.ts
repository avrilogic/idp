// The backend of the API tests, with the built web app: a debug build reads it
// from dist/ when it starts.
import { cpSync, existsSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import type { TestProject } from 'vitest/node';
import api from '../api/setup.js';

declare module 'vitest' {
	export interface ProvidedContext {
		/** A service for one file alone: the map holds only so many programs. */
		houseUrl: string;
	}
}

const dist = '../backend/crates/server/dist';

export default async function setup(project: TestProject) {
	if (!existsSync('build/index.html')) throw new Error('build the web app first: npm run build');
	if (existsSync(join(dist, 'index.html'))) throw new Error(`there is an app in ${dist} already; take it away first`);
	const added = readdirSync('build');
	cpSync('build', dist, { recursive: true });
	const clean = () => added.forEach((name) => rmSync(join(dist, name), { recursive: true }));
	const stops: (() => void)[] = [clean];
	const stop = () => stops.reverse().forEach((s) => s());
	try {
		stops.push(await api(project));
		const house = { provide: (key: string, value: string) => key === 'otherUrl' && project.provide('houseUrl', value) };
		stops.push(await api(house as unknown as TestProject));
		return stop;
	} catch (err) {
		stop();
		throw err;
	}
}
