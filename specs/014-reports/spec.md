# Reports

**Feature**: `014-reports` | **Created**: 2026-12-27 | **Status**: built in 1.0.0

**Input**: Jean, 2026-12-27: a way to report bugs and wishes from within idp, as his other programs have it. The inbox is postgate, a program of his for the
reports of many programs.

How it works and how it is switched on: [docu/reports.md](../../docu/reports.md).

## User stories

### US1 Somebody reports a problem (P1)

Who is signed in opens *Report a problem* in the user menu, says what it is (bug, idea, question), writes one line and a
description, adds a picture if they like, and gets a number.

1. **Given** an inbox is set, **when** somebody sends a report, **then** the operator's inbox has it with kind, text, page,
   browser, version and picture, and the person sees its number.
2. **Given** the answer of the inbox was lost, **when** the same report is sent once more, **then** it arrives once.
3. **Given** the box *Send this along* is not ticked, **then** neither page nor browser leave the browser.
4. **Given** no inbox is set, **then** the entry is not in the menu and the call is refused.
5. **Given** the inbox does not answer, **then** the person reads that and keeps what they wrote.

### US2 The operator answers (P2)

1. **When** the operator answers in the inbox, **then** the person gets it by mail within about a minute, once.

## Requirements

- **FR-1401** Only signed-in people, 10 reports an hour each.
- **FR-1402** The inbox gets the ids of tenant and account, no name and no address.
- **FR-1403** The page is a path. A question mark or a `#` in it is refused, not only left out by the page (T60).
- **FR-1404** idp stores nothing of a report; it remembers how far the answers are read.
- **FR-1405** The key goes to the address the operator has set and to no other: no redirects, no proxy, time limit.
- **FR-1406** The address of the inbox is a setting of the machine, not of a tenant: who administers a tenant cannot send idp
  anywhere.

## Left out

- Reporting before signing in: strangers could fill the inbox. Who cannot sign in needs a person, not a form.
- Reports of installations that others run, to the author: they have the issues of the public repository.
- A list of one's own reports.
