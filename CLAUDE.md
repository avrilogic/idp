# idp — notes for agents

What it is: README.md. Principles: `.specify/memory/constitution.md`; read it
before changing behaviour, above all principle II (the core knows no
technology). How the parts fit: `docu/architecture.md`.

**State: all phases but 007 and 008 are built.** Read `docu/design.md` first, then the
phase in `specs/`. Before changing sign-in, sessions, keys or permissions, read
`docu/threat-model.md` and name the threat you touch. The decisions in `docu/design.md`
are Jean's; do not reopen them.

## Rules

- Documentation, UI text and comments in English; Mermaid where a diagram
  helps.
- **This repository is public.** No secrets, and nothing about the machines, networks, names or gaps of a real
  installation: neither in files nor in commit messages, issues or pictures. Examples use `example.org`, invented people and
  the addresses meant for documentation.
- Test what you changed, once; no whole suites to be on the safe side. CI runs
  everything.
- Features go through Spec Kit: `/speckit-specify`, `/speckit-plan`,
  `/speckit-tasks`, `/speckit-implement`. The task list is deleted when the feature is done.
- Every input field gets the no-fill attributes (`webui/src/lib/no-fill.ts`);
  exceptions for idp's own sign-in pages: constitution, IV.
- Never a native select, neither `<select>` nor `native-select` of shadcn-svelte:
  `webui/src/lib/components/Choose.svelte`, or `ui/select` below it. A test looks for it.
- Forms: `createForm` (`webui/src/lib/form.ts`), `FormField` and a Valibot schema
  in `<module>/schema.ts`; state in the address: `useSearchParams` of runed
  (`docu/architecture.md`).
- SvelteKit 3 or newer, never 2. Look up the newest major version before
  adding a dependency; exceptions go into `docu/versions.md`.
- If the architecture test fails, move the code. Do not widen the test.
- A rule belongs into the aggregate, not into a handler and not into SQL. A
  port method is named after what the module needs, not one per screen.
- Generated code (`webui/src/lib/gen`,
  `backend/crates/api/idp.binpb`) is never edited; `npm run gen` writes it.
- After `npx shadcn-svelte add`, compare `git diff webui/package.json`: the
  tool writes older versions.
- Vulnerabilities and updates: skill `deps-update`, `docu/updates.md`.
- Admin things go under `/admin` (user menu → Administration), never into
  the main navigation; the user's own settings under Account.
- What people notice goes into `CHANGELOG.md` with the change. Whether it is a major, minor or patch version:
  `docu/releases.md`. A page that looks different gets new pictures (`docu/development.md`, *Pictures*).
- Commit and merge into `master` on your own. The same for a
  version, its tag and the roll-out, as soon as the checks and CI are green (`docu/releases.md`); say so afterwards.

## Checks before a commit

```sh
cd webui && npm run gen                       # changes nothing that is checked in
npm run check && npm test && npm run build
cd ../backend && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
IDP_TEST_REQUIRE_DB=1 cargo test --workspace && cargo build
cd ../webui && IDP_BIN=../backend/target/debug/idp npm run test:api
node scripts/deps.mjs audit                   # from the root
```

They need `docker compose up -d db mail` (PostgreSQL on localhost:5440, Mailpit on 1025/8025).
