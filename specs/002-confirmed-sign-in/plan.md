# Plan: Confirmed sign-in

**Spec**: [spec.md](spec.md) · **Design**: [confirmed-sign-in](../../docu/confirmed-sign-in.md) · **On the wire**: [contracts/http.md](contracts/http.md) · 2026-12-26

## What is built where

| Repository | What |
|---|---|
| idp | a module `stream`: numbered events per program until it has taken them, a comparison, an events key; *Devices* and *Health* say who has not been reached |
| idp-kit, Go and Rust | a **watch**: polls, checks, keeps the state as one text in the program's store, answers what a session and an account may do; the test idp learns the events and how to misbehave |
| starter-template, both backends | the session keeps idp's `sid`; the callback waits for the watch; each request asks it |

## Decisions

| | Decided | Why |
|---|---|---|
| P1 | **The kit applies the rule** and keeps the state as one text in the program's store, as the guard does for rights. The program has two calls: *confirm* at the callback, *look* at each request. FR-105 wanted the rule in the module of every service | Written before the guard existed. Six services times two languages would each keep tables, locks and a state machine; the text needs two functions that every connected service has already (`load`, `swap`). One set of cases still runs in both languages |
| P2 | **Events about sessions are written by the transaction that causes them; events about accounts come from a comparison** of what the program was told last with what is true now, made when it asks | Both lose nothing. The second also covers what no single change causes: a role that ends by its date, a group that changes for a hundred people. And a quick off and on is one event or none |
| P3 | **Numbers are given when the program asks**, under the lock of its stream, in the order in which the events were written | The transaction that ends a session then locks nothing that another one could wait for: no deadlock, no order of streams to keep. An event that depends on another is written after it, because the row they share was locked |
| P4 | *open* for a program means: the account is active **and** may use the program | For the program both are the same: nothing of this person goes on there, API keys included |
| P5 | A program asks with a **token of its own** (`client_credentials`, 10 min), as the CAEP interoperability profile has it | Foreign receivers can do it; the body of a poll is JSON and has no room for a client assertion |
| P6 | A stream begins with the first **comparison** (or, for foreign receivers, with the standard's *create*). No stream, no events | Programs that never ask leave no pile |
| P7 | No `credential-change` and no event for a whole account | A new password ends the other sessions, and each of them is an event. More would tell a program something that it does not need |

## Tables (`0018_streams.sql`)

| Table | |
|---|---|
| `client_accounts` | who has been at which program, with which scopes; what the program was told last. Kept after the account is gone, until that was told |
| `streams` | one per program: last number, last question, closed since |
| `events` | what it has not taken yet; without a number until it asks |
| `program_tokens` | tokens of programs, as hash |
| `signing_keys.purpose` | `tokens` or `events`, two key sets |

A trigger on `codes` writes the announcement, the one that exists on `service_sessions` the end. Neither streams nor events nor tokens are in the backup:
after a restore the `epoch` is another one, and every program compares.

## Threats touched

T6 (events), T23 (old copy), T30 (other server under the internal name), T37 (one odd account stops the stream).
