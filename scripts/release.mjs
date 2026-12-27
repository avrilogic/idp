// Builds, signs and rolls out a version (docu/deployment.md, "A new version").
//
//   node scripts/release.mjs build <image name>        from the commit that is checked out
//   node scripts/release.mjs check <image@sha256:…>
//   node scripts/release.mjs roll-out <image@sha256:…> -- <command with {image}>
//
// Whoever can push an image under idp's name must not become idp (threat T35).
// So the image is built and signed here, not in the CI, and the command that
// rolls it out first checks the signature. It is made with ssh-keygen, which every
// machine has already.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(import.meta.dirname, '..');
const NAMESPACE = 'idp-release';

/** Where the signatures and the key are; the key's public half is not in the repo, or whoever changes the repo could change it. */
export const places = (env = process.env) => ({
	releases: env.IDP_RELEASES || join(ROOT, 'releases'),
	key: env.IDP_RELEASE_KEY || join(homedir(), '.ssh', 'idp-release'),
	signers: env.IDP_RELEASE_SIGNERS || join(homedir(), '.config', 'idp', 'release-signers')
});

function run(command, args, options = {}) {
	const done = spawnSync(command, args, { stdio: 'inherit', cwd: ROOT, ...options });
	if (done.error) throw new Error(`${command}: ${done.error.message}`);
	if (done.status !== 0) throw new Error(`${command} ${args[0]} failed\n${done.stderr ?? ''}`.trim());
	return String(done.stdout ?? '').trim();
}
const git = (...args) => run('git', args, { stdio: 'pipe' });

/** The digest of an image that is named by it. A tag names whatever was pushed last. */
export function digestOf(image) {
	const [, digest] = /^[^\s@]+@sha256:([0-9a-f]{64})$/.exec(image) ?? [];
	if (!digest) throw new Error(`name the image by its digest, name@sha256:…, not ${JSON.stringify(image)}`);
	return digest;
}

const statement = (digest, commit) => `idp release\ndigest sha256:${digest}\ncommit ${commit}\n`;

export function sign(image, commit, at = places()) {
	const file = join(at.releases, digestOf(image));
	mkdirSync(at.releases, { recursive: true });
	writeFileSync(file, statement(digestOf(image), commit));
	rmSync(`${file}.sig`, { force: true });
	// Asks for the passphrase, or for a touch of the security key.
	run('ssh-keygen', ['-Y', 'sign', '-f', at.key, '-n', NAMESPACE, file]);
}

/** The commit that somebody signed for this image; throws if nobody did. */
export function check(image, at = places()) {
	const digest = digestOf(image);
	const file = join(at.releases, digest);
	if (!existsSync(`${file}.sig`)) throw new Error(`there is no signature for ${image}`);
	const said = readFileSync(file, 'utf8');
	const [, commit] = /\ncommit ([0-9a-f]{40})\n$/.exec(said) ?? [];
	if (!commit || said !== statement(digest, commit)) throw new Error('what was signed is another image');
	const how = ['-Y', 'verify', '-f', at.signers, '-I', 'release', '-n', NAMESPACE, '-s', `${file}.sig`];
	run('ssh-keygen', how, { stdio: 'pipe', input: said });
	return commit;
}

/**
 * What an image of a commit is called: its number if the commit is tagged as a
 * version, else after the commit. `tags` are those of the commit, `read` reads a file of it.
 */
export function versionOf(commit, tags, read) {
	const [tag, another] = tags.filter((t) => /^v\d+\.\d+\.\d+$/.test(t));
	if (!tag) return `sha-${commit.slice(0, 7)}`;
	if (another) throw new Error(`this commit has two versions, ${tag} and ${another}`);
	const version = tag.slice(1);
	const [, said] = /^\[workspace\.package\]\r?\nversion = "([^"]+)"/m.exec(read('backend/Cargo.toml')) ?? [];
	if (said !== version) throw new Error(`the tag says ${version}, backend/Cargo.toml says ${said}`);
	if (!read('CHANGELOG.md').includes(`\n## ${version} (`)) throw new Error(`CHANGELOG.md has nothing about ${version}`);
	return version;
}

function build(name) {
	if (!name || /[@\s]|:[^/]*$/.test(name)) throw new Error('name the image without a tag');
	git('fetch', '--quiet', '--tags', 'origin', 'master');
	const commit = git('rev-parse', 'HEAD');
	if (git('branch', '--remotes', '--contains', commit, '--list', 'origin/master') === '') {
		throw new Error('this commit is not in origin/master');
	}
	const version = versionOf(commit, git('tag', '--points-at', commit).split(/\r?\n/), (file) => git('show', `${commit}:${file}`));
	const work = mkdtempSync(join(tmpdir(), 'idp-release-'));
	const tag = `${name}:${version}`;
	try {
		// Exactly the commit, without what else lies in the folder.
		git('archive', '--format=tar', `--output=${join(work, 'src.tar')}`, commit);
		const src = join(work, 'src');
		mkdirSync(src);
		run('tar', ['-xf', '../src.tar'], { cwd: src });
		const labels = [`org.opencontainers.image.revision=${commit}`, `org.opencontainers.image.version=${version}`];
		run('docker', [
			...['buildx', 'build', '--push', '--platform', 'linux/amd64', '--tag', tag, '--build-arg', `VERSION=${version}`],
			...labels.flatMap((l) => ['--label', l]),
			...['--metadata-file', join(work, 'built.json'), src]
		]);
		const digest = JSON.parse(readFileSync(join(work, 'built.json'), 'utf8'))['containerimage.digest'];
		const image = `${name}@${digest}`;
		sign(image, commit);
		console.log(`\nbuilt and signed ${version}:\n${image}`);
	} finally {
		rmSync(work, { recursive: true, force: true });
		// It is in the registry now.
		spawnSync('docker', ['image', 'rm', tag], { stdio: 'ignore' });
	}
}

function main([what, image, dashes, ...command]) {
	if (what === 'build') return build(image);
	if (what === 'check' || (what === 'roll-out' && dashes === '--' && command.some((c) => c.includes('{image}')))) {
		const commit = check(image);
		console.log(`signed for commit ${commit}`);
		if (what === 'roll-out') run(command[0], command.slice(1).map((c) => c.replaceAll('{image}', image)));
		return;
	}
	throw new Error('build <image name> | check <image@sha256:…> | roll-out <image@sha256:…> -- <command with {image}>');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	try {
		main(process.argv.slice(2));
	} catch (err) {
		console.error(`release: ${err.message}`);
		process.exitCode = 1;
	}
}
