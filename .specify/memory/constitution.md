# idp Constitution

**What this is for:** one own place for the identities and rights of all the
services that somebody runs, for one tenant first and more later. The design: `docu/design.md`.

## Core Principles

### I. Keep it simple

One binary, one PostgreSQL database, one static SvelteKit app served by that
binary. The binary has three roles: `serve`, of which one writes at a time, a second
one only as its copy; `outpost`, which has no database of its own beyond a file and is
started beside a reverse proxy; and `witness`, which keeps one line that says who writes. No message broker, no cache server, no second service, no ORM. A
dependency comes in only when it saves clearly more than it costs, and the
plan names why. When two designs both work, the one with less code wins, even
if it is less general. What is "nice for later" goes to a *Later* list in the
spec, not into the code.

### II. A core that knows no technology

The backend is cut by business module (`tenant`, `account`), not by layer.
Each module has a core: its rules, its use cases and its ports. SQL, HTTP and
protobuf are adapters around it. `docu/architecture.md` shows the parts.

1. **A change of state is decided by a method of the aggregate.** SQL stores
   the result and nothing more: no `UPDATE … WHERE state = 'draft'` that
   replaces a rule, no rule in a handler.
2. **The core uses the standard library and the kernel only**, and
   `idp-rights`, our own crate without dependencies, which programs use as well. The
   architecture test checks it. If it fails, the code is in the wrong place.
   Widening its lists is an amendment of this document, never a fix on the
   way.
3. **A port exists only for what leaves the process or is not predictable**:
   database, network, clock, ids, randomness. It belongs to the module that
   uses it and is named after what that module needs, not after a table or a
   product.
4. **One port method is one transaction**, and no network call happens while
   one is open. What must survive a crash in between gets a state of its own
   (`sending`).
5. **Every store method over owned data takes the actor and filters by it.**
   What belongs to somebody else is "not found". Each store has a test for
   this.
6. **Protobuf types stay in `rpc`**, and one function turns errors into
   Connect codes.
7. **The core reads no clock and makes no ids.** They come in as values, so
   every rule can be tested with fixed ones.
8. **A module without a rule of its own gets no aggregate.** Use case and
   store are enough (`account`). A list that decides nothing reads flat rows,
   but still through the port and with the actor.

Deliberately absent: event buses, CQRS, unit-of-work objects, a repository
per table, DTOs per layer, dependency-injection containers.

Things are saved with the version they were read with. If somebody was
faster, the call fails with `aborted` and changes nothing.

### III. The contract lives in `proto/`

The Connect services under `proto/idp/v1/` are the only interface of the
backend. Code for the backend and the web app is generated (`npm run gen`),
checked in and never edited by hand. A change starts in the proto and stays
backward compatible within `v1`. Plain HTTP exists for the probes, the web
app, the endpoints whose form a standard prescribes (OpenID Connect, OAuth,
Shared Signals, later AuthZEN and SAML), the two by which programs send their
manifest and fetch their rights, and the certificate of idp's own CA;
`specs/001-accounts-and-oidc/contracts/` lists them. They call the same use cases.

### IV. Nothing is trusted

- Every call needs a session except those on the list of public calls; a new
  service is closed until somebody opens it.
- The backend checks everything again; the web app only decides what to show.
- Outgoing calls go to addresses the operator allowed, follow no redirects and
  have a time limit.
- Password managers stay out of every field: the components in
  `webui/src/lib/components/ui` set the attributes of `webui/src/lib/no-fill.ts`,
  raw fields spread `noFill()`, and a test looks for those that do not. The
  only exceptions are sign-in fields (`autocomplete="username"` or
  `"current-password"`). On idp's own pages for signing in and for choosing the
  central password also `"username webauthn"`, `"one-time-code"` and
  `"new-password"`: there a password manager is wanted.
- Secrets come from the environment, never from the repo, and no log, answer
  or error text shows them.

### V. Tested against the real thing

- Rules: plain tests of the aggregate, every action in every state.
- Stores and adapters: against a real PostgreSQL and a real HTTP server on
  localhost. No mocks.
- User stories: through the contract, as a browser would, in
  `webui/tests/api`. Every acceptance scenario has one.

### VI. Current dependencies

Before a dependency is added, its newest major version is looked up, not
remembered (`npm view <pkg> dist-tags`, `node scripts/deps.mjs outdated`).
Where the newest does not fit, `docu/versions.md` says why, with evidence.
SvelteKit is 3 or newer, never 2. A known vulnerability is fixed before other
work (`docu/updates.md`).

### VII. It guards others, so it fails closed

- What cannot be decided is a no: a missing policy, an error in a policy, a copy
  that is too old, a sign-in without its confirmation. "Nothing configured" never
  means "everything allowed".
- One writer. Copies say how old they are and never go back to an older state.
- An e-mail address, a user name or any other likeness never links two accounts.
- Standards are used as written; what is ours are rules on top, and no
  cryptographic construction ever is. Signatures and passkeys come from maintained
  libraries. Rights are evaluated by `idp-rights`: a closed form without a language,
  which is compared with a maintained library in its tests. If it ever needs a
  language, it takes that library.
- Every table has the tenant in its keys and row level security. A test calls every
  store method with a foreign tenant.
- A change and its audit entry are one transaction.
- Secrets that must be read again are sealed with a key outside the database;
  everything else is stored as a hash.
- Nothing that is needed to repair idp may need idp (`docu/operations.md`).
- A change to sign-in, sessions, keys or permissions names the threat it touches in
  `docu/threat-model.md`.

## Technical Guardrails

- Rust (edition 2024), axum, `connectrpc` with `buffa`, PostgreSQL 19 through
  `sqlx`, plain SQL files as migrations. Workspace in `backend/`.
- SvelteKit 3 as a static SPA (`adapter-static`, `ssr = false`), Svelte 5
  runes, Tailwind CSS 4, shadcn-svelte, Connect-Web. App in `webui/`.
- Times are stored as `timestamptz` and shown in the browser's zone.
- UI text, identifiers, comments, commit messages and documentation in
  English. Mermaid where a diagram makes something clearer.
- An error says what is wrong and what to do; a refused limit names the limit.

## Development Workflow

- Features are specified with Spec Kit under `specs/NNN-name/`
  (`spec.md` → `plan.md` → `tasks.md`). An open `[NEEDS CLARIFICATION]` blocks
  the next document.
- A task is done when the checks in `CLAUDE.md` pass.
- A change of the database is a new numbered file; an applied one is never
  edited.
- What is merged and what becomes a version is decided by the maintainer.

## Governance

This constitution takes precedence over plans and tasks. A plan that deviates
says why under *Complexity Tracking*. Amendments change the version (MAJOR: a
principle removed or redefined; MINOR: one added; PATCH: wording) and the
date below.

**Version**: 1.3.1 | **Ratified**: 2026-12-24 | **Last Amended**: 2026-12-27
