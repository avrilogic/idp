// FR-078: only what was signed with the release key is rolled out.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { check, sign, versionOf } from './release.mjs';

const dir = mkdtempSync(join(tmpdir(), 'idp-release-test-'));
after(() => rmSync(dir, { recursive: true, force: true }));

const newKey = (name) => {
	const key = join(dir, name);
	assert.equal(spawnSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', key]).status, 0);
	return key;
};
const [key, other] = [newKey('key'), newKey('other')];
const signers = join(dir, 'signers');
writeFileSync(signers, `release namespaces="idp-release" ${readFileSync(`${key}.pub`, 'utf8')}`);
const at = { releases: join(dir, 'releases'), key, signers };
const [commit, digest] = ['c'.repeat(40), 'a'.repeat(64)];
const image = `registry.test/idp@sha256:${digest}`;

/** Runs the command as somebody would who rolls out; says whether it came to that. */
const rollOut = (what) => {
	const env = { ...process.env, IDP_RELEASES: at.releases, IDP_RELEASE_SIGNERS: signers };
	const script = join(import.meta.dirname, 'release.mjs');
	const done = spawnSync(process.execPath, [script, 'roll-out', what, '--', process.execPath, '-p', '"rolled out {image}"'], { env, encoding: 'utf8' });
	return { ran: done.stdout.includes(`rolled out ${what}`), said: done.stderr };
};

test('an image is called after its version', () => {
	const files = (toml, log) => (file) => (file === 'CHANGELOG.md' ? `# Changelog\n\n## ${log} (2027-01-01)\n` : `[workspace.package]\nversion = "${toml}"\n`);
	assert.equal(versionOf(commit, ['v1.2.3', 'tried'], files('1.2.3', '1.2.3')), '1.2.3');
	assert.equal(versionOf(commit, ['', 'v1.2.3-rc1'], files('1.2.3', '1.2.3')), 'sha-ccccccc');
	assert.throws(() => versionOf(commit, ['v1.2.3'], files('1.2.2', '1.2.3')), /Cargo.toml says 1.2.2/);
	assert.throws(() => versionOf(commit, ['v1.2.3'], files('1.2.3', '1.2.2')), /nothing about 1.2.3/);
	assert.throws(() => versionOf(commit, ['v1.2.3', 'v1.2.4'], files('1.2.3', '1.2.3')), /two versions/);
});

test('a signed image', () => {
	sign(image, commit, at);
	assert.equal(check(image, at), commit);
	assert.ok(rollOut(image).ran);
});

test('only a signed image is rolled out', () => {
	const unsigned = `registry.test/idp@sha256:${'b'.repeat(64)}`;
	assert.deepEqual([rollOut(unsigned).ran, rollOut('registry.test/idp:edge').ran], [false, false]);
	assert.match(rollOut(unsigned).said, /no signature/);

	// The signature of another image.
	for (const end of ['', '.sig']) copyFileSync(join(at.releases, digest + end), join(at.releases, 'b'.repeat(64) + end));
	assert.throws(() => check(unsigned, at), /another image/);

	// Signed with another key, or changed after signing.
	sign(unsigned, commit, { ...at, key: other });
	assert.throws(() => check(unsigned, at));
	assert.equal(rollOut(unsigned).ran, false);
	const file = join(at.releases, digest);
	writeFileSync(file, readFileSync(file, 'utf8').replace('c'.repeat(40), 'd'.repeat(40)));
	assert.throws(() => check(image, at));
});
