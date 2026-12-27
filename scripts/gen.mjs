// Writes all generated code: `npm run gen` in webui/ (npm puts buf on the
// path). Check in what changes; CI compares.
import { spawnSync } from 'node:child_process';

const root = new URL('..', import.meta.url);

function run(command, { dir = '.', env = {} } = {}) {
	console.log(`> ${command}`);
	const r = spawnSync(command, { cwd: new URL(dir + '/', root), env: { ...process.env, ...env }, shell: true, stdio: 'inherit' });
	if (r.status !== 0) process.exit(r.status ?? 1);
}

// The contract: proto/ into TypeScript and the backend's language.
run('buf lint');
run('buf generate');
// The Rust build reads this file and then needs neither buf nor protoc.
run('buf build --as-file-descriptor-set --exclude-source-info -o backend/crates/api/idp.binpb');
