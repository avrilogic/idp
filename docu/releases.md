# Versions of idp

idp has a version number since 1.0.0 (2026-12-27), after [Semantic Versioning](https://semver.org). What changed:
[CHANGELOG](../CHANGELOG.md). How a version is built, signed and rolled out: [deployment](deployment.md#a-new-version).

## What a number promises

The number is for two readers: whoever runs idp, and whoever wrote a program that asks it.

| | Raised when |
|---|---|
| **Major**, 2.0.0 | somebody has to do something: a setting or command is gone or means something else, a program has to be changed, an upgrade needs a step by hand |
| **Minor**, 1.1.0 | there is something new, and whoever does nothing notices no harm |
| **Patch**, 1.0.1 | something was wrong and is right now, holes included |

Covered by it:

- **Settings and commands**: the variables in [configuration](configuration.md), `idp …`, the files and scripts in `deploy/`.
- **What programs use**: OpenID Connect with its claims, the second channel, rights and manifests, connecting by one line, keys of agents, moving
  accounts. The contracts are in `specs/*/contracts/`.
- **The database**: every 1.x starts on the data of any earlier 1.x and brings it up to date by itself. One version back works
  [without a restore](deployment.md#a-new-version). A backup of any earlier 1.x can be restored.

Not covered: the Connect services in `proto/`. They belong to the web app, which comes with the program and never apart from it. The
crates in `backend/` are not a library.

## Which kit fits

[idp-kit](https://code.jeanavril.com/jean/idp-kit) has a number of its own. Every 1.x of the kit works with every 1.x of idp. If a kit is too old
for a new kind of rule, it refuses what the rule is about instead of passing over it, and idp's page of rules names the program.

## Making a version

1. `backend/Cargo.toml`, `[workspace.package]`: the new number; `cargo check` writes it into `Cargo.lock`.
2. `CHANGELOG.md`: a section with the number and the day, written for whoever runs idp.
3. Commit, push, wait for the CI.
4. `git tag v1.2.3 && git push origin v1.2.3`
5. `node scripts/release.mjs build <image name>` ([deployment](deployment.md#a-new-version)). It refuses if tag, `Cargo.toml` and `CHANGELOG.md` do not agree.

A commit without a tag can be built as well, to try it. It is called after its commit, `sha-1a2b3c4`, and is no version.

A number that is out is never used for something else; a mistake becomes the next one. The next patch for a hole comes for the
newest version only.
