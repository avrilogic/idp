// SC-006: every threat of phase 1 names a test, and the test is there.
import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

const BUILT = ['1', '2', '3', '4A', '4B', '5', '6', '12A', '12B', '13', '14', '16', '17', '18'];
const root = join(import.meta.dirname, '..');
const read = (file) => readFileSync(join(root, file), 'utf8');

test('every threat of what is built names its tests', () => {
	const [threats, tests] = read('docu/threat-model.md').split('\n## Tests\n');
	const rows = (text) => [...text.matchAll(/^\| (T\d+) \|(.*)\|$/gm)];
	const phases = (row) => row.split('|').at(-1).split(',').map((p) => p.trim());
	const wanted = rows(threats).filter(([, , row]) => phases(row).some((p) => BUILT.includes(p)));
	const named = new Map(rows(tests).map(([, id, row]) => [id, row]));
	assert.ok(wanted.length > 20);
	assert.deepEqual([...named.keys()], wanted.map(([, id]) => id).sort((a, b) => a.slice(1) - b.slice(1)));

	const files = ['backend/crates/*/src/**/*.rs', 'backend/crates/*/tests/*.rs', 'webui/tests/**/*.test.ts', 'scripts/**/*.test.mjs'];
	const code = files.flatMap((f) => globSync(f, { cwd: root })).map(read).join('\n');
	for (const [id, row] of named) {
		for (const [, name] of row.matchAll(/`([^`]+)`/g)) {
			const there = /^\w+$/.test(name) ? code.includes(`fn ${name}()`) : code.includes(`('${name}'`);
			assert.ok(there, `${id}: there is no test ${name}`);
		}
	}
});
