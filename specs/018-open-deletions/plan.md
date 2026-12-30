# Plan: Open deletions

**Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

Nothing new goes over the wire. A program names all its accounts whenever it compares, once a day and right after it has cleared up. So *done* is an account that is missing there, and idp only has to stop forgetting.

```mermaid
sequenceDiagram
    participant I as idp
    participant K as idp-kit
    participant P as Field Notes
    I->>I: 30 days are over: account deleted, id kept
    I->>K: gone for good
    Note over I: open at Field Notes
    K->>P: gone(sub), until it works
    K->>I: compare: all accounts, without this one
    Note over I: nothing is left there
    P->>P: an old backup is put back
    K->>I: compare: all accounts, with this one
    I-->>K: gone
    Note over I: open again
```

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| How does idp learn that it is done? | from the comparison | a question over the [channel](../017-settings-of-programs/plan.md) would need a new kit in every program, and a channel. The list says what *is*, not what the program believes to have done; it works for programs that are connected today |
| And a program that does not name all? | it is not known, and the page says so | guessing would show *done* where a name still stands |
| Where is it kept? | `client_accounts`, whose row now stays. `gone_accounts` for the ids | the row already says who has been where. A table of open things beside it could contradict it |
| Read the ids from the log? | only once, when the tables change | the log is for people; no answer to a program should hang on its wording |
| How long are the ids kept? | without an end | a backup of a program can be of any age. A random id is about nobody once everything else is gone |
| Told again and again? | the event once, the comparison each time | the kit keeps by itself who is not done yet, and tries again |
| A program that says it itself, and is switched off for good | remove it, or wait: its stream ends after 30 days without a question, then it can be ticked off | |
| Mail to administrators? | no | *Worth a look* is enough for something that has waited 30 days |

## Parts

| | |
|---|---|
| Migration 0027 | `gone_accounts`, `client_accounts.told_gone`, `streams.names_all`. Version 1.3 runs on them and forgets as before |
| `core/stream` | `OpenDeletions`, `ClearingUp`; the rule who may tick off |
| `server/stream/pg.rs` | the row stays; clearing up is read from the comparison; ids that were deleted answer `gone` |
| `server/account/pg.rs`, `restore.rs`, `backup.rs` | the id is written in the transaction that deletes, and by the journal |
| `proto` | `deletion.proto`: `DeletionService`, for administrators |
| Pages | a section on the page of the program, a line under *Worth a look* |

## Threats

T69 a false *gone* empties accounts at programs. T70 a deletion does not arrive, or is undone by an old backup. T23 is as before: a program takes nothing from an older idp.
