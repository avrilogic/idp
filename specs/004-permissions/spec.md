# Feature Specification: Permissions

**Created**: 2026-12-24, written anew 2026-12-25 · **Status**: [decided](../../docu/permissions.md#decisions-that-are-jeans); cuts A and B are built in 1.0.0,
C and D are not · **Needs**: [009](../009-sign-up-and-kit/spec.md), [011](../011-administration/spec.md). Not 002.

**Input**: "Permissions scoped to resources, as at AWS … as a kind of add-on for each service, or RBAC instead. The service could offer a kind of YAML that says which resources have which
permissions". And on 2026-12-25: "What makes sense, how does one build it so that it really works well with several applications, too? AWS is a great model, but surely they
have problems as well, which we can solve while we design this, so that it lasts longer."

[Design](../../docu/permissions.md) · [research](../../docu/permissions-research.md) · [plan](plan.md) · contracts: [manifest](contracts/manifest.schema.json),
[example](contracts/example.manifest.yaml), [what a program sends and gets](contracts/http.md), [cases](contracts/cases.json)

**The idea:** a program says what can be done in it, in a file. An administrator gives roles in one place, for all programs, and always sees before saving who gains and who
loses. The program decides by itself with a copy, and every no has a reason.

Built in cuts, each useful if the next never comes: **A** roles, **B** rules, **C** single things, **D** idp's own administration. A and B are planned here; C and D are described as far as A must not stand
in their way.

## User Scenarios & Testing

Ada administers. Bob, Cleo and Dan are people; Bob and Cleo are in the group *family*. *Field Notes* is a program with the roles *Reader* (for everybody who may use it), *Editor* and
*Administrator*, KataLab another one.

### User Story 1 - Giving a role (cut A, Priority: P1)

1. **When** Ada gives *family* the role *Editor* in Field Notes, **Then** Bob and Cleo can write pages there within 2 s, without signing in again.
2. **Given** Dan may not use Field Notes, **When** Ada gives him *Reader*, **Then** he is let in by that; she does not have to do it twice.
3. **When** Ada gives Bob *Administrator* until 30 June with the reason "moves the archive", **Then** it ends to the second at that time, also when idp is away, and end and reason
   stand on the page and in the log.
4. **Given** the choice is made but not saved, **Then** Ada reads which of the actions Bob gains, which he had already and by what, and whether he is let in by it.
5. **When** she takes *Editor* away from Bob, who also has it through *family*, **Then** the page says before that nothing changes and why.
6. **When** she takes the last role of somebody who was let in by it alone, **Then** they are signed out there, and it says so before.
7. **Then** the page of the program shows whether the change has arrived there.

### User Story 2 - What may they do? (cut A, P1)

1. **When** Ada opens Bob's page, **Then** she sees for each program what he may do and through what: himself, a group, everybody.
2. **When** she opens *family*, **Then** she sees what membership gives in every program.
3. **When** she opens Field Notes, **Then** she sees who has which role, and what each role contains.
4. **Then** the map of the administration shows at each stop as what somebody is let in, and an empty place lets in with a role.

### User Story 3 - Why not? (cut A, P1)

1. **Given** Dan presses something he may not do, **Then** Field Notes says what is missing, by its title, and who can help; no rule, no network.
2. **When** Ada asks *Why not?* for Dan and the same action, **Then** she sees every step with "fits" or "does not", and which roles contain it.
3. **Then** the answer comes from the same code that answers in Field Notes, and names the version that has arrived there.

### User Story 4 - A new version of a program (cut A, P1)

1. **Given** a manifest with a new action in no role, **Then** it counts at once, and the action is refused to all.
2. **Given** one that adds *Delete notebooks* to *Editor*, **Then** it waits; Ada sees "Bob and Cleo could then delete notebooks"; until her yes the old one counts and the program runs.
3. **Given** a version that takes something from a role, **Then** it counts at once.
4. **Given** an older image is started, **Then** nothing changes, and its actions work as before.
5. **Given** a mistake in the file, **Then** the program's log and its page at idp name all mistakes with their places, and the version before goes on.
6. **Given** nobody was ever let in, **When** a program sends its first manifest, **Then** it counts at once, for nobody gets anything by it.

### User Story 5 - A program that had roles of its own (cut A, P1)

1. **Given** Field Notes has its own roles and is set to `compare`, **Then** its own roles go on deciding, and its log names each answer that would differ, once per person, action and day.
2. **When** it is set to `idp`, **Then** idp's roles decide for connected accounts, and the program's own for the others.
3. **Given** a program without idp, **Then** the same manifest gives the same answers with roles from its own database.
4. **Then** the program's page at idp shows with which value it runs.

### User Story 6 - Not more than the administrator sees (cut A, P1)

1. **Given** *family* is *Administrator* in Field Notes, **When** Ada puts Dan into *family*, **Then** she reads that he can manage people in Field Notes by it, and confirms with her passkey.
2. **Then** the same holds for an invitation into *family*, for letting everybody in, for an own role that is changed, and for a manifest she accepts.
3. **Given** the change gives nobody more to manage, **Then** no touch is asked for. Taking away never asks for one.
4. **Given** somebody else changed rights while Ada was reading the preview, **Then** her change is refused, and the page shows how it is now.

### User Story 7 - An own role (cut A, P2)

1. **When** Ada makes *Night shift* from two chosen actions, **Then** it can be given like the program's own.
2. **When** the program brings new actions, **Then** *Night shift* does not grow; the page says how many came since.
3. **Given** nobody has it any more, **Then** the overview offers to remove it.

### User Story 8 - One sentence for all programs (cut B, P1)

1. **When** Ada saves "Nobody manages anything in any program, unless from Home or with a passkey", **Then** it holds in every connected program within 2 s, also for programs that are connected later.
2. **Given** Bob is *Administrator* and outside, signed in with a password, **When** he manages people, **Then** Field Notes sends him to idp for the passkey and back to the same place, and it works.
3. **Given** Field Notes does not know the address of the person, **Then** the rule applies.
4. **Given** the rule would keep Ada herself out from where she is, **Then** she reads that before saving.
5. **Then** no role, no order and no other rule lifts it.
6. **Given** an action with `proof: second_factor`, **Then** the same happens without a rule.

### User Story 9 - Rights on one thing (cut C, not planned in detail)

1. **When** Ada presses in Field Notes "give somebody rights on this" at notebook 42 and chooses Cleo and *Editor* at idp, **Then** Cleo can write in that notebook and its pages, and in no other.

### User Story 10 - One role at a time (in the programs, P2)

1. **Given** Ada is *Administrator* in Field Notes, **When** she chooses *Switch role* there, **Then** she can choose *Editor* and *Reader* too, which lie in it, and "all my roles".
2. **When** she chooses *Reader*, **Then** pages and calls answer as to a reader, a line on every page says so, and her other browser is as before.
3. **When** she then tries to delete a notebook, **Then** she reads that another of her roles has that, and the log names the chosen role.
4. **When** somebody takes *Administrator* from her meanwhile, **Then** she has what everyone has, until she chooses again.
5. **Then** no choice lets her do anything that she cannot do without one.

### Edge cases

- **idp is away:** the copy goes on; nothing that manages after 15 min, nothing at all after 24 h. The program says "cannot be reached", not "you may not".
- **A program starts while idp is away:** its stored copy counts, with its age.
- **A restore:** the epoch is higher, the version may be lower; programs take the new pair. Rights are as in the backup, and the page after a restore says so.
- **idp set up anew under the same name:** the epoch must be higher as well, or programs would refuse everything ([plan](plan.md#data)).
- **Somebody signs in for the first time:** the kit fetches at once; until then there is only "not let in yet", for a second.
- **Suspended:** gone from every bundle at once. The session at the program goes on until 002, without rights.
- **A role disappears from a manifest** while somebody has it: they lose it at once; the grant stays and is shown as "the role no longer exists". If the role comes back, that is
  gaining, and waits.
- **Two instances of a program** with different images: the higher version counts, the older image's actions still exist as retired ones.
- **An action is renamed:** the program's roles and own roles take it along. If the new name existed before, it is gaining.
- **The program's kit is too old for a rule:** it refuses what it does not understand. The page of rules says "does not hold in KataLab: kit too old" instead of silence.
- **Nobody may use a program any more**, or its last administrator goes: allowed, but said before.

## Requirements

| | Requirement | Cut | Accepted when |
|---|---|---|---|
| FR-301 | Manifest as in the schema. Unknown fields are refused, all mistakes are named with their place. Beyond the schema: every name exists; no circles; nothing that manages, needs `proof` or is `person_only` in an `everyone` role. What this idp cannot do yet (`proof` before B, `things` before C) is refused and named | A | a set of broken files, one per rule; the example holds |
| FR-302 | A manifest is taken only at the internal address, from a program that proves itself, for this program alone, and for the same `software` as before | A | another program's key; the public address; another `software` (T17) |
| FR-303 | One function compares who may do what before and after, for every person, action and thing. Weaker safeguards count as gaining (`proof`, `person_only`, `manage` → lower, a lost "lies in", a rename onto something that existed) | A | a table of changes, each with who gains; random changes: nothing gained that it did not name |
| FR-304 | A manifest by which nobody gains counts at once; else it waits. Lower version: ignored. Same version with other content: refused. An action that is missing is retired for 90 days | A | US4 |
| FR-305 | Every call that can change rights goes through FR-303: roles, own roles, groups and members, invitations, access of a program, manifests, rules, networks. Gaining what manages needs the touch for this one act (FR-022) | A, B | US6; a test finds every store method that writes to one of these tables and expects it in the list (T40) |
| FR-306 | A change carries the state it was previewed with, and is refused if that is not the state any more | A | two at once: one gets `aborted` |
| FR-307 | A grant lets in. Its end, its removal and the end of a group's membership sign out whoever has no other way in, in the same transaction or, for an end by time, within a minute | A | US1.6; `may_use` in SQL and in the core agree on a table of cases |
| FR-308 | The bundle has what [the contract](contracts/http.md#the-bundle) says and nothing else; `(epoch, version)` only goes up, also across a restore and setting up anew | A | a program that has a higher one refuses (T23); another program's bundle cannot be fetched (T4) |
| FR-309 | A change reaches a connected program within 2 s, 99 of 100 | A | measured from commit to commit |
| FR-310 | The kit evaluates in the order of the design; every error is a no; a key never satisfies a condition about signing in | A | [cases.json](contracts/cases.json) in Rust and Go; the same cases and 10,000 random ones agree with Cedar |
| FR-311 | idp's pages use the same evaluator as the kit in Rust | A | the crate is the same, by the lock file |
| FR-312 | The kit keeps its copy in the program's store and knows its age across a restart | A | restart without idp: goes on; clock set back: counts as old |
| FR-313 | `who(action)` and `which(who, action)` agree with `check` | A | by counting, over the cases |
| FR-314 | Refusal: the person reads the title of the action and who can help; the log of the program has person, action, thing, reason, id, version | A | US3.1; the answer to the browser has nothing about rules and networks (T43) |
| FR-315 | `own`, `compare`, `idp` as a setting of the program, `own` without it. One account has one source | A | US5 (T44) |
| FR-316 | Everything given, taken, accepted and refused is in the log in the same transaction, with the effect in words | A | the test of T33 over the new calls |
| FR-317 | A rule: who, what, where, unless, from the fixed lists. Unknown is not met. Several rules: all; several conditions: one | B | US8; an unknown condition in a bundle is refused (T41) |
| FR-318 | *Needs* leads to idp with `max_age` or `acr_values` and back to the same place; only the same account lifts the session | B | US8.2; somebody else signs in: nothing changes (T39) |
| FR-319 | A program says how it learns the client address; without it, no network is ever met, and the page of rules says so | B | US8.3 (T42) |
| FR-320 | No page has a native select; every field has the no-fill attributes; state in the address; 360 px, all looks and colours | A, B | the tests that exist already, over the new pages |
| FR-321 | One role at a time: only the chosen role counts, as if it were all they were given; offered are their own and those that lie in one of them; kept with the session of the program | kit | US10; over random cases it answers as if it were given alone, and Cedar agrees |

## Success Criteria

- The first program runs a week in `compare` without a difference that nobody can explain, then with `idp`, and nobody notices.
- Ada gives somebody a role in under 20 seconds, from the first page of the administration.
- For every refusal in a program's log, *Why not?* names the same reason.
- A new program with a manifest needs no change at idp but accepting it.
- Asked "who can delete something in KataLab?", Ada answers from one page, without opening KataLab.

Threats touched ([threat model](../../docu/threat-model.md)): A5; T3, T17, T23, T25, T26, T32 change, T40 to T44 are new.

## Not here

| | Where |
|---|---|
| Rights on single things, begun in the program | cut C, when a program needs it |
| Administrators for single programs; idp's own manifest | cut D |
| Ending sessions at the program | [002](../002-confirmed-sign-in/spec.md) |
| Rights of machines and agents of their own | [006](../006-machines-and-agents/spec.md). Here a key has at most what its owner has |
| The reverse proxy (edgegate, the author's) | stays outside: whoever controls idp must not control it |
| Exceptions in rules, times of day, comparisons, labels, patterns | not wanted ([why](../../docu/permissions.md#rules)) |
| Unused rights, watching rules, asking for a right, kept assertions, AuthZEN, TypeScript | [later](../../docu/permissions.md#later-not-planned) |
| Taking over the roles people have in a program today, by a machine | there are few: they are given by hand, and `compare` shows whoever was forgotten |
