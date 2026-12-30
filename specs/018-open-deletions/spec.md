# Feature Specification: Open deletions

**Created**: 2026-12-30 · **Status**: built, for the version after 1.3 · **Needs**: [002](../002-confirmed-sign-in/spec.md), [003](../003-accounts-from-services/spec.md), and in the programs idp-kit 1.5 with
[*Gone for good*](../../docu/programs.md#gone-for-good)

**Input**: idp remembers whom it has deleted, learns from each program whether it has cleared up after them, and shows where that is still open.

[Plan](plan.md), [on the wire](../002-confirmed-sign-in/contracts/http.md#comparing-own). In the examples Bob has left, Ada administers, and *Field Notes* is a program where Bob has been.

## What is missing today

30 days after Bob was removed, idp deletes him and tells the programs once: gone for good. Then it forgets that he was ever there.

| | What is wrong with it |
|---|---|
| Field Notes fails while it clears up, or its kit is too old to do anything | nobody notices. Bob is gone in idp, and his name stands in Field Notes for ever |
| An old backup is put back in Field Notes | Bob is there again. idp answers *unknown*, and nothing is ever deleted for that: an idp that was restored itself says the same of people who are well |
| A program that never asks idp for anything | has never heard of it, and nobody is told to look there |

## User Scenarios & Testing

### User Story 1 - It is done, and idp knows (P1)

1. **When** Bob is gone for good, **Then** Field Notes empties his account, and with its next comparison idp notes in the log that nothing is left there.
2. **Then** Ada has seen nothing of it: there was nothing to do.

### User Story 2 - It stays open (P1)

1. **Given** Field Notes cannot clear up, **When** a day has gone by, **Then** *Worth a look* on Ada's first page says "Field Notes may still have 1 deleted account".
2. **When** she opens it, **Then** the page of Field Notes shows since when, and the id under which Field Notes knows him. No name: idp has none any more.
3. **When** Field Notes has cleared up at last, **Then** both are gone by themselves.

### User Story 3 - An old backup in a program (P1)

1. **Given** Bob was cleared up after, **When** Field Notes is put back to a state in which he is there, **Then** idp says *gone* once more, and Field Notes empties him once more.
2. **Given** an id that idp has never heard of, **Then** the answer is *unknown*, as before, and nothing is deleted.

### User Story 4 - A program that does not say (P2)

1. **Given** a program that hears nothing from idp, or does not say which accounts it has, **Then** it stands there at once, with what to do: look there, and tick it off.
2. **When** Ada ticks it off, **Then** the log says that it was she.
3. **Given** a program that says it itself, **Then** nobody can tick anything off for it.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-1801 | idp keeps the id of every account that it has deleted for good, and when. Nothing else, and without an end | US3 |
| FR-1802 | Whoever has been at a program stays an open deletion there until the program has cleared up | US2 |
| FR-1803 | A program that names all its accounts in a comparison has cleared up after everybody who is missing there | US1.1; without `all_accounts` nobody counts as missing |
| FR-1804 | A program that names a deleted account hears `gone`, however long ago that was. With `all_accounts` it is open again | US3.1 |
| FR-1805 | `gone` is said only of ids that idp has deleted itself, never of one that it does not know, and never while the account exists (T69) | US3.2 |
| FR-1806 | An administrator can tick off what a program does not say itself | US4 |
| FR-1807 | Both stand in the log: that a program has cleared up, and who ticked off | US1.1, US4.2 |
| FR-1808 | The first page names a program that says it itself after a day, every other one at once | US2.1, US4.1 |
| FR-1809 | A backup of idp holds all of it, and the journal brings back what came after | restore |
| FR-1810 | The ids that are in the log already are taken over with the change of the tables | an old backup of a program from before this version |

## Not here

- **What each program does with it.** That is up to the program; idp only learns that nothing is left that is connected with the account.
- **Showing beforehand what will happen** in each program when somebody leaves. A question over the [channel](../017-settings-of-programs/spec.md), later.
- **Copies of a program's data in its own backups.** They run out by themselves, and the text about data protection of the program has to say when.
