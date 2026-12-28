# Implementation Plan: Notifications

**Date**: 2026-12-28 | **Spec**: [spec.md](spec.md) | **State**: built on 2026-12-28

## Summary

The outbox stays what it was, a table and a loop, and gets two things: a turn, so that one process sends, and names for events. Mails are described
once and written twice. A new module `notification` holds the kinds, the choices and the list; it knows no mail and no address. `letters.rs` stays the
only place where a module's news become words, and asks the new module which way they go.

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| Who sends? | whoever holds the turn in `mail_turns`: a row with a name and a minute | an advisory lock hangs on one connection of the pool for as long as somebody sends, and nobody can read who has it. A row can be read, tested and runs out by itself |
| A sender that is elected for good? | no, a turn for as long as there is something to send | nothing to keep alive while nothing happens, and a second process takes over without noticing that there was a first |
| Whose clock? | that of the database | the clocks of two machines differ, and a minute is short |
| Do the turns suffice against two mails? | no, events have names as well | two processes that notice the same thing write it down one after the other; turns only keep one row from being sent twice |
| Exactly once? | cannot be had with SMTP; sent again in doubt, with the same `Message-ID` | [docu/mail.md](../../docu/mail.md#one-event-one-mail) |
| Templates from a library? | none: seven blocks in Rust and one page of HTML | a template language brings a second way to escape. MJML would be a build step with Node for one page |
| What may be switched off? | a list for each kind, in the core | the page shows it, but the rule has to hold for a call too |
| How do fewer mails come? | keys once a day, an ordinary hand-over never, one address instead of all | what guards the account comes as before |
| Every address, one address? | by what happened, not by a choice | the mailbox in the wrong hands may be the chosen one |
| Agents that ask: copied into the list? | no, asked where they wait | a copy has to be taken back in every way in which a wish ends |
| Yes to an agent from the list? | no, *Look at it* leads to the page | the yes needs a fresh sign-in, and the page says what it means |
| Is the list in the backup? | the choices are, the list is not | it goes back 90 days and says nothing that the log does not |

## Order

1. `Paper` and the mails; the outbox with turns and events (migration 0024).
2. Module `notification`, the choice, the mail of the day, one address or all.
3. Bell, page, choice; the browser test goes through all looks.
4. The same module in the starter template, for Go and for Rust.

## What came out differently

- **An open window kept its person signed in for ever.** The bell asks once a minute, and every call counted as a use of the session. This call does
  not count any more (`access::BY_ITSELF`).
- **Several addresses** came with Jean's word on the draft (US5).
