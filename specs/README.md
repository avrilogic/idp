# Phases

Order, reasons and what is left out: [docu/design.md](../docu/design.md#phases). Every
phase is useful if the next one never comes.

These specs are the record of how idp was designed, not a manual: they say what was asked for and why it was answered like this. "Jean" in them
is the author, "we" and "our" are his; Ada and Bob are invented. "The template" is his starter project for new services, which is not public. How to use what came of it stands in [docu](../docu/design.md).

| Phase | State | Delivers | |
|---|---|---|---|
| 001 Accounts and OpenID Connect | built in 1.0.0 | central accounts, with which people sign in to finished software | [spec](001-accounts-and-oidc/spec.md), [plan](001-accounts-and-oidc/plan.md) |
| 009 Signing up through idp, and the kit | built in 1.0.0 | one account for all services; `idp-kit` for Go and Rust; the starter template connects by settings | [spec](009-sign-up-and-kit/spec.md), [plan](009-sign-up-and-kit/plan.md) |
| 010 A face for idp, in four looks | built in 1.0.0 | the way to the program, the map of where one is signed in, four looks to choose from | [spec](010-looks/spec.md), [plan](010-looks/plan.md) |
| 011 An administration one likes to open | built in 1.0.0 | first page with what needs somebody, the map of who may use what | [spec](011-administration/spec.md), [plan](011-administration/plan.md) |
| 012 Pairing | built in 1.0.0, without recipes for finished software | a program connects itself with one line, or asks to be connected | [spec](012-pairing/spec.md), [plan](012-pairing/plan.md) |
| 002 Confirmed sign-in | built in 1.0.0 | event streams, and the kit that listens to them: a sign-in counts when both sides have confirmed it, and ends everywhere at once | [spec](002-confirmed-sign-in/spec.md), [plan](002-confirmed-sign-in/plan.md) |
| 003 Accounts from services | built in 1.0.0 | password typed in the service; moving accounts that exist, and back | [spec](003-accounts-from-services/spec.md), [plan](003-accounts-from-services/plan.md) |
| 004 Permissions | roles and rules are built in 1.0.0; rights on single things and handing on idp's own administration are not | manifest, roles, rules for all programs, "why not?" | [spec](004-permissions/spec.md), [plan](004-permissions/plan.md) |
| 013 Two instances | built in 1.0.0 | a second idp on another host takes the place of the first: by command, or by itself with a witness | [spec](013-instances/spec.md), [plan](013-instances/plan.md) |
| 005 Outposts | built in 1.0.0 | a sign-in before apps that have none, beside nginx, Caddy or Traefik | [spec](005-outposts/spec.md), [plan](005-outposts/plan.md) |
| 006 Machines and agents | built in 1.0.0 | keys for scripts and agents, OAuth for MCP, AuthZEN | [spec](006-machines-and-agents/spec.md), [plan](006-machines-and-agents/plan.md) |
| 014 Reports | built in 1.0.0 | *Report a problem* in the user menu, answers by mail | [spec](014-reports/spec.md) |
| 015 Notifications | built in 1.2.0 | a bell with what happened, a choice of what comes by mail and to which address, mails as text and HTML, one sender among several processes | [spec](015-notifications/spec.md), [plan](015-notifications/plan.md) |
| 016 Service identity | built in 1.2.0 | a program gets a role in another program itself, instead of working with the key of a person | [spec](016-service-identity/spec.md), [plan](016-service-identity/plan.md) |
| 017 Settings of programs | built in 1.3.0 | what each program tells somebody, set in one place, over a channel that programs keep open; an address for each program, a language for all | [spec](017-settings-of-programs/spec.md), [plan](017-settings-of-programs/plan.md) |
| 018 Open deletions | built in 1.4.0 | idp remembers whom it has deleted, and shows where a program has not cleared up after them | [spec](018-open-deletions/spec.md), [plan](018-open-deletions/plan.md) |
| 019 Devices of programs | built in 1.5.0 | a program that shows news on phones and browsers has a column for it on idp's page | [spec](019-devices-of-programs/spec.md), [plan](019-devices-of-programs/plan.md) |
| 020 One mail for several changes | built in 1.5.0 | what somebody changes within a few minutes comes in one mail; one address for the mails and all programs at once | [spec](020-one-mail-for-several/spec.md), [plan](020-one-mail-for-several/plan.md) |
| 007 Tenants for others | not built | operators, tenant admins, own domain | [spec](007-tenants/spec.md) |
| 008 SAML and more providers | not built, only if an app needs it | SAML as provider; GitHub, Apple | [spec](008-saml-and-providers/spec.md) |

They stand in the order in which they were built. The numbers are older: some phases were cut out of others, or put before them.

## Not tried yet

Built, and covered by tests, but not yet done once by hand with the real thing:

| Phase | What |
|---|---|
| 001 | idp switched off, and everything tried that has to work without it (FR-076, [the list](../docu/operations.md#nothing-that-repairs-idp-may-need-idp)) |
| 003 | that Google gives one person the same subject in two Google projects (FR-214). Google documents it so; moving accounts by their Google link rests on it |
| 006 | a real app such as claude.ai or Claude Code that connects itself, from outside (story 2) |
| 009 | a new project from the template, one of each kind, signing people up through idp in a browser, and with Google |
| 013 | the machine that writes, switched off without warning while real programs are connected (SC-1303, SC-1304). It was tried with [containers](../docu/deployment.md#drills) and a test program |
| 014 | a report that goes into a real postgate, and its answer by mail |
| 017 | a hand-over between two instances while programs keep a channel open |
| 016 | a first pair of real programs for a week, and the key that it had before ended (SC-1601); idp switched off for an hour meanwhile (SC-1603) |

Known gap: the names of own roles are not in what a program fetches, so [*Switch role*](../docu/permissions.md#one-role-at-a-time) offers only the roles of the manifest.

## How a phase begins

A short spec becomes a full one (`/speckit-clarify`, `/speckit-plan`, `/speckit-tasks`)
right before it is built. The list of tasks goes when they are done. Numbers like time limits are in one place:
[design, Numbers](../docu/design.md#numbers).
