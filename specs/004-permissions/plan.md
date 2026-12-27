# Implementation Plan: Permissions

**Date**: 2026-12-25 | **Spec**: [spec.md](spec.md) | **State**: decided on 2026-12-25; cuts A and B are built in 1.0.0; C and D are only kept possible.

## Summary

idp gets one module, `permission`. It takes manifests, keeps grants and own roles (cut B: rules), makes from them one bundle for each program, and compares before every change who may do
what. The kit fetches the bundle and answers in the program. The heart, "may they?", is a small crate without dependencies that both sides use.

```mermaid
flowchart LR
    subgraph kit [repository idp-kit]
        R["idp-rights (Rust)<br/>check · which · who<br/>no dependencies"]
        GO["rights (Go)"]
        CA[cases.json] -.-> R
        CA -.-> GO
        CE[against Cedar,<br/>tests only] -.-> R
        F["idp-kit: fetch, keep,<br/>freshness, manifest"] --> R
    end
    subgraph idp
        P["core: permission<br/>manifest · grant · rule<br/>rights · weigh · bundle · explain"] --> R
        S[server: tables,<br/>two endpoints, RightsService] --> P
        W[webui: Roles, Give,<br/>Why not?, Rules] --> S
    end
    F -- "bundle, manifest<br/>internal address" --> S
```

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| Cedar or own? | own closed form; Cedar in the kit's tests | [research](../../docu/permissions-research.md#cedar-weighed-again). Decided (P1) |
| Where does the evaluator live? | crate `idp-rights` in the repository of the kit, no dependency at all; `idp-core` uses it | "the same code" is only true if it is the same crate. A copy in idp would be a third version to keep in step |
| Is all of it evaluated from cut A on? | yes: grants, things, rules, proof | it is one function with one set of cases. A program that has moved need not be touched for B and C. What A leaves out are tables and pages, and they are the expensive part |
| Manifest into tables or kept whole? | whole, as JSON, read into the aggregate `Catalogue` | nothing queries single actions in SQL; one row, one version, as with `clients`. Grants name a role by its name; there is no foreign key that a rollback could break |
| Push of changes or fetching? | a question that waits, version by content | no event stream needed; a lost message cannot exist |
| Bundle made when? | when somebody asks and something has been told by the database (`Db::listen`), and at the start of each question. Same content: same version | a change of name or a new photo makes no version. No list of "what must raise the version" that somebody forgets to extend |
| Signed? | no | the receiver fetched it itself, over TLS that only idp's CA can speak for. Needed when somebody passes it on ([design](../../docu/permissions.md#where-it-is-decided)) |
| Preview: a call of its own or an option on each call? | one call, `Weigh`, which takes any change that others would take | the page for giving, for groups, invitations and manifests show the same thing by the same component |
| Old access lists (`client_access`, `client_groups`) | stay for "let in, without a role" | programs without a manifest need nothing else. `may_use` gets a third source, grants |
| Taking over today's role holders | by hand | in each program there are fewer than ten |

## Technical Context

**idp**: as it is; no new dependency but `idp-rights`. **Kit**: 0.2.0 with cut A, no new dependency in Go; in Rust none for programs; `cedar-policy` only in a member of the workspace that is never published. Looked up when added.

**Testing**: rules of the module as tables; `may_use` in SQL against the core; stores against PostgreSQL; endpoints and stories through the contract; pages in the browser. Only what is touched.

**Size**, counted from this plan: cut A one module of the core with seven files, one migration with four tables, two endpoints, one service with nine calls, four new pages and additions to five, the evaluator and the
fetching in two languages. That is about [009](../009-sign-up-and-kit/plan.md), which was planned and built in one day, idp and kit and template together. Cut B is about half of it: two tables, four calls, one page with
a form, and the way back from idp in kit and template. Moving a program costs its own time: little where rights come from one function, much where a hundred places ask for a flag.

## Constitution Check

| Principle | Result |
|---|---|
| I simple | no language, no engine, no server; one table a word. The evaluator knows more than cut A shows: [below](#complexity-tracking) |
| II core | all rules in `core/src/permission`; amended for `idp-rights`: [below](#complexity-tracking) |
| III contract | administrators over Connect; the two endpoints for programs are plain HTTP although no standard prescribes them: [below](#complexity-tracking) |
| IV trust | manifest: strict, limited, from the program's own key; no address in it; text is shown as text |
| V real tests | PostgreSQL, real HTTP, no mocks; the kit's test idp gives old, broken and strange bundles |
| VI versions | looked up when added |
| VII fails closed | every error is a no; unknown is not met; copies know their age and never go back. Wording on policy evaluation: [below](#complexity-tracking) |

## The module

`backend/crates/core/src/permission/`

| File | Holds | Rule in it |
|---|---|---|
| `manifest.rs` | `Manifest::read`: everything beyond the schema; `Catalogue`: accepted, waiting, retired | `Catalogue::receive(manifest, …) → Accepted, Waiting, Older, Refused` |
| `grant.rs` | `Grant`, `OwnRole`; who, role, until, why, by whom; taken away is an end with a name, not a deletion | a role must exist; an end lies ahead; only one of the same kind |
| `rights.rs` | `Rights::of(state)`: from people, groups, access, grants, catalogue (B: rules) to what `idp-rights` evaluates, for one program | the only place where groups become people |
| `weigh.rs` | `weigh(before, after) → Effect { gains, loses, let_in, shut_out, weaker, manages }` | `manages` decides on the touch |
| `bundle.rs` | `Bundle::from(rights, …)`, its fixed spelling and its hash | |
| `explain.rs` | every step with its facts, from the trace of `idp-rights`; what comes closest | |
| `ports.rs`, `mod.rs` | `RightsStore`, use cases | |

`weigh` tries all cases: for each program that the change touches, each person, each action, for the whole program (C: and each thing a grant names). Ten people, ten programs and thirty actions are 3,000. For somebody new it
compares a person who has nothing yet.

`idp-rights` gives `check` with a trace, and `check` alone is the last entry of it. So the explanation cannot say something else than the decision.

**Every change of rights** runs in one use case, `change_rights(change, seen, act)`:

1. load the state with its number; if `seen` is another number: `aborted`;
2. apply the change to a copy, by the aggregate's method;
3. `weigh` both; if it `manages` and there is no touch for this call: `NeedsAct`, which the server answers with the header `idp-act`, as today;
4. save with the entry in the log, and raise the number.

`SetGroups`, `RemoveGroup`, `Invite`, `SetAccess` go through the same door. In `access.rs` there is a third kind beside `Admin` and `Act`: `Weighed`, an administrator who may have to confirm. For an
invitation the rights are weighed when it is sent; when it is accepted, it gives what the groups give at that time, as today.

## Data

`0013_permissions.sql` (the next free number when it is built). Tenant in every key, row level security, as everywhere.

| Table | Columns |
|---|---|
| `catalogues` | `client_id` (key), `software`, `accepted` (jsonb: version, manifest), `waiting` (jsonb, may be null), `retired` (jsonb: actions with the roles that had them, since when), `failed` (jsonb: the last refused one, its mistakes, when), `help` (who can help; empty: the administrators), `version` |
| `own_roles` | `id` (key), `client_id`, `name`, `actions` (text[]), `made_with` (version of the manifest), `gone_at` |
| `grants` | `id` (key), `client_id`, `role` or `own_role`, `account_id` or `group_id` or `everybody`, `until`, `why`, `given_by`, `given_at`, `taken_by`, `taken_at`; exactly one of each choice; no two alike that are not taken |
| `bundles` | `client_id` (key), `version`, `hash`, `changed_at`; what the program told: `asked_at`, `has_epoch`, `has_version`, `mode`, `reads` |

- `tenants.rights_state` (bigint): the number that a preview carries.
- `may_use()` gets `OR EXISTS` a grant that is not taken and not over, for the person, their groups or everybody. `Client::may_use` in the core learns the same.
- `end_lost_access` also after an update of `grants`; and once a minute for ends by time.
- `NOTIFY rights` by a trigger on `accounts` (state), `group_members`, `groups`, `client_access`, `client_groups`, `clients`, `grants`, `own_roles`, `catalogues` (B: `rules`, `networks`), for each statement. Too often does
  no harm: same content, same version.
- **`epoch`**: the design calls it a time, the code counts from 1. For an idp set up anew under the same name that would be lower than what programs have seen, and they would refuse everything. So the migration sets it to the
  seconds of the clock, and a restore to the higher of "one more" and the clock. To be checked with the names in the backup, which use it.
- Cut B, `0015_rules.sql`: `rules` (`id`, `name`, `who`, `what`, `programs`, `unless`, `made_by`, `made_at`), `networks` (`id`, `name`, `ranges`); `catalogues.knows_where`, `bundles.tells_where`. Removed rules are deleted, the log keeps them
  ([why](../../docu/permissions.md#built-differently)).

A grant that is taken away stays as a row with its end. It answers "until last week they had it", and several instances will need it. Rows older than two years go with the same rule as the log.

## Contract

`proto/idp/v1/rights.proto`, `RightsService`:

| Call | Access | Does |
|---|---|---|
| `ListRights(program or all)` | admin | catalogue with levels, own roles, grants, what waits, what failed, whether it has arrived, mode. For all at once, because the map needs that |
| `GetHolderRights(person or group)` | admin | by program: what results, and through what |
| `Weigh(change)` | admin | effect, whether it needs a touch, the number of the state. Changes nothing. `change` is one of: give, take, own role, remove own role, accept, members, invitation, access (B: rule, network) |
| `GiveRole` | weighed | person, group or everybody; role; until; why |
| `TakeRole` | weighed | |
| `SetOwnRole` | weighed | new or changed |
| `RemoveOwnRole` | weighed | also ends its grants |
| `DecideManifest(program, version, accept)` | weighed | *Not now* leaves it waiting, without the line on the first page |
| `WhyNot(person, program, action, circumstances)` | admin | the steps |
| *B:* `ListRules` | admin | rules with whom each concerns today, networks, what every program makes of them, where the administrator is |
| *B:* `SetRule`, `RemoveRule`, `SetNetwork`, `RemoveNetwork`, `SetKnowsWhere(program, yes)` | weighed | `Weigh` also answers what the administrator could no longer do from where they are |

`SetGroups`, `RemoveGroup`, `Invite`, `SetAccess` get `seen`, the number of the state, like all that is weighed. If rights change between reading and pressing, the call is refused; without a number it is weighed again.

For programs: [http.md](contracts/http.md). Both endpoints only at the internal address (`rights.rs`); a program that keeps nothing secret gets nothing there.

## Pages

| | New | Added to |
|---|---|---|
| A | `/admin/programs/[id]/give`, `/admin/programs/[id]/role` (own role), `/admin/programs/[id]/manifest` (asks for more), `/admin/why` | program (*Roles*), person (*What they may do*), groups (what membership gives), overview (stops with roles, new lines under *Worth a look*), invitation (effect) |
| B | `/admin/rules`, `/admin/rules/rule` (the form) | program (*Rules*, with the switch *It knows where people are*), person and group (*Not always*), *Why not?* (from where, signed in with what) |

One component `Effect.svelte` shows what `Weigh` answers, everywhere. One function works out the texts ("Bob keeps Editor, through Family"), tested without a page, like `accessPlan`. Sketches: [design](../../docu/permissions.md#the-pages).

## The kit

0.2.0, both languages:

```rust
let rights = Rights::start(settings, include_str!("…/manifest.json"), store, Mode::from_env())?;
match rights.check(&who, "page.edit", &Thing::whole(), &now) {
    Answer::Yes(_) => …,
    Answer::Needs(proof) => …,      // B: rights.prove_again(proof, back_to)
    Answer::No(reason) => …,        // reason.for_person(), reason.for_log()
}
```

- `store` is a port with two methods, *load* and *save*, over one row in the program's database.
- Without idp: `Rights::own(manifest, |who| roles)` answers with roles the program keeps itself. This is what the template uses, with and without idp.
- `compare` runs both and gives back the program's answer.
- The kit has a test that a program calls: every action that the code asks for is in the manifest, and the other way round.
- Build step: YAML to JSON. In Rust in `build.rs`, in Go by `go generate`; what comes out is checked in, so an image needs nothing more.

The template gets the port `rights`, a small manifest, and a test that no handler asks for a role. That comes at the end, when two programs have shown what it has to look like.

## Order of work

1. `idp-rights` in Rust, then Go; cases; against Cedar. *Nothing of idp is touched, and the design is proven or not.*
2. idp: module, tables, `weigh`, the old calls through the new door. From here on US6 protects groups, too.
3. idp: endpoints, bundle. Kit: fetching, keeping, `compare`.
4. idp: calls and pages.
5. **The first program**, one that asks by action already: manifest from its contract, `compare` for a week, then `idp`.
6. Cut B: rules, networks, the way back. First rule on Jean's word.
7. **The second program**: its flags become actions; a week of `compare`.
8. Template.

After steps 4, 5, 6 and 7 one can stop.

## Risks

| Risk | Answer |
|---|---|
| Our own evaluator is wrong | small, no dependency, cases, random comparison with Cedar, used by idp's own pages every day; every error is a no. A wrong "yes" is still possible, as with any code that decides. `compare` shows it for a week before it counts |
| The list of conditions grows into a language | the [line](../../docu/permissions.md#rules) is written down |
| idp's rights are wrong and lock everybody out of a program | the program's own accounts and `create-admin` do not ask idp; `own` is one setting |
| A program shows a button and refuses when it is pressed | the web app asks `which`; the backend decides again |
| Levels are chosen carelessly, and a rule misses an action | the page for accepting shows the level of each; a test in the program can demand one for calls with audit |
| A program cannot reach the internal address | it cannot have its roles from idp, only the sign-in. Named on its page |
| Many people | aim: 10,000 in under 1 s and 2 MB; differences instead of the whole come when that is not enough |

## Complexity Tracking

What deviates from the [constitution](../../.specify/memory/constitution.md), and the text put there on 2026-12-25 with version 1.2.0, after Jean's yes (P1).

| Principle | Before | Now | Why the simpler way does not do |
|---|---|---|---|
| II.2 | "The core uses the standard library and the kernel only." | add: "*and `idp-rights`, our own crate without dependencies, which programs use as well.*" | a copy of the evaluator in the core would keep the wording and lose the point: what *Why not?* says must be what the program does |
| III | "Plain HTTP exists for the probes, the web app, and the endpoints whose form a standard prescribes" | add: "*and the two by which programs send their manifest and fetch their rights*" | a program proves itself there exactly as at the token endpoint, in the same form fields and by the same function. Connect has no place for that, so it would need a second way to prove oneself |
| VII | "Signatures, passkeys and policy evaluation come from maintained libraries." | "Signatures and passkeys come from maintained libraries. *Rights are evaluated by `idp-rights`: a closed form without a language, which is compared with a maintained library in its tests. If it ever needs a language, it takes that library.*" | the maintained library [answers differently](../../docu/permissions-research.md#cedar-weighed-again) in the two languages we need, skips a deny that fails, and cannot answer who gains by a change |
| I ("later" goes to a list, not into the code) | | none, an exception: the evaluator knows things, rules and proof before their pages exist | they are about 60 of its 150 lines and belong to one order of steps. Adding them later would mean a new kit in every program, and a time in which some do not know what a rule is |
