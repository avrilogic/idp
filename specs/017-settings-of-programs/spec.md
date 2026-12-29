# Feature Specification: Settings of programs, in one place

**Created**: 2026-12-29 · **Status**: built in 1.3.0 ·
**Needs**: [002](../002-confirmed-sign-in/spec.md), cut 1 of [012](../012-pairing/spec.md), [015](../015-notifications/spec.md)

**Input**: whoever is signed in at idp says there what each of their programs tells them, for all of them on one page. Each program keeps its own page for it. The settings stay with the program and are asked for live; if it
is away, they are greyed out at idp. Beside it a few things that people want to say once for all programs: where mails go, and which language they read.

[Plan](plan.md), [what goes over the wire](contracts/channel.md), [how to use it](../../docu/notifications.md#in-your-programs). In the examples *Field Notes* and *Digest* are programs, and Ada uses both.

## In short

- *Account → What comes, and how* has idp and each program of Ada's below each other. She opens one and sees the same choices as in the program itself.
- **The program has the settings, and the last word.** idp keeps no copy. What guards an account stays on, whatever idp says.
- idp never calls a program. The program keeps **a channel** open to idp, a two-way stream of Connect RPC, and idp asks its questions over it. No channel: the program is away, and its part is grey.
- *Everywhere: only what is urgent* does it for all that are there, and names those that it did not reach.
- Two values belong to idp itself, because they are about the person and not about a program: **the address that a program knows**, for each of them, and **the language**.

## Who has what

| | Lives | Works while the program is away | Why |
|---|---|---|---|
| Which news come, and on which way | in the program | no, grey | the program knows its kinds, and what must never be silent. Two copies would drift apart |
| The address that a program knows | in idp | yes, it hears of it later | idp has the addresses and has checked them |
| The language | in idp | yes | it is the same person everywhere |

## User Scenarios & Testing

### User Story 1 - Everything on one page (Priority: P1)

1. **Given** Ada uses Field Notes and Digest, **When** she opens the page, **Then** idp, Field Notes and Digest stand there with what goes for each: *Only what is urgent*, *My own choice*.
2. **When** she opens Field Notes, **Then** she sees its kinds with its own words, and what always comes.
3. **When** she sets *Comments* to once a day, **Then** Field Notes does so from that moment, and shows it on its own page.
4. **When** she changes something in Field Notes itself, **Then** idp shows it the next time she looks.
5. **Then** a link leads to the page in Field Notes.

### User Story 2 - A program is away (P1)

1. **Given** Digest does not run, **Then** its part is grey and says so, within 3 seconds, and nothing there can be pressed.
2. **Then** the others work meanwhile; nobody waits for Digest.
3. **When** Digest is back, **Then** *Try again* shows its choices.
4. **Given** it goes away between looking and choosing, **Then** the choice is refused and the page says that nothing was changed. Nothing is kept for later.

### User Story 3 - Everywhere (P1)

1. **When** Ada chooses *Only what is urgent* for everywhere, **Then** she reads which programs it goes to, and which of them have a choice of her own that it replaces.
2. **Then** she reads where it was done and where not: "Done in idp and Field Notes. Digest is away and stays as it was."

### User Story 4 - What must not be silent (P1)

1. **When** somebody asks Field Notes over idp to stop telling about the account, **Then** Field Notes refuses, as on its own page.
2. **Then** the log of idp says who chose what for which program, and from where.
3. **Given** a program answers with a text of a megabyte, with choices that do not exist or with a link to somewhere else, **Then** the page shows none of it.
4. **Given** a program asks for or answers about somebody who does not use it, **Then** it learns nothing: idp asks each program only about people who use it.

### User Story 5 - An address for each program (P1)

1. **Given** Ada has two confirmed addresses, **When** she chooses the second one for Field Notes, **Then** she confirms that it is her, and Field Notes hears of it within 2 s. If idp keeps her account there, its mails go there; an account that is only linked keeps its own address.
2. **Then** all her addresses are told, and the log says it.
3. **When** she removes that address from her account, **Then** Field Notes gets the primary one again.
4. **Given** a program that does not hear of changes, such as finished software, **Then** there is nothing to choose: it may know people by their address, and would take her for somebody else.
5. **Given** she has one address, **Then** the page does not ask.

### User Story 6 - The language (P2)

1. **When** Ada chooses *Deutsch*, **Then** programs learn it when she signs in and within 2 s where she is signed in, as `locale`.
2. **Then** a program that speaks it answers idp's questions in it.
3. **Given** she chose nothing, **Then** programs learn nothing, and do as before.
4. **Then** the page says that a program can only follow if it speaks the language.

### User Story 7 - What was there before (P1)

1. **Then** programs with an older kit work without a change and are named on the page as having settings of their own only.
2. **Given** idp is older than the kit, **Then** the program works, and asks again now and then.
3. **Then** signing out everywhere does not depend on the channel.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-1701 | A program keeps one two-way stream to idp's internal address (`ChannelService.Open`), opened with a token of its own. idp calls no program ([design](../../docu/design.md), idea 4) | US1, US2 |
| FR-1702 | Both sides say something at least every 20 s; whoever hears nothing for 60 s takes the channel for dead. The program opens it again, later each time, up to 30 s apart | a cut wire on either side |
| FR-1703 | idp ends a channel when the token is over or the program may not come any more, and when idp stops | removes the program: over within 25 s; and no question goes to it from that moment |
| FR-1704 | A question waits 3 s for its answer. There is none: *away*. Nothing is kept or asked again by itself | US2 |
| FR-1705 | A question names one account and only goes to a program that this account uses | US4.4 |
| FR-1706 | The answer describes what there is to choose: kinds with name and sentence, ways, and what always comes. idp shows it as text, cuts what is too long, and drops what it does not know | US4.3 |
| FR-1707 | The program decides about each change as if the person had made it there | US4.1; the rule is the same function |
| FR-1708 | A change through idp stands in idp's log, and says *through idp* to the program | US4.2 |
| FR-1709 | idp remembers which programs have opened a channel and what they can be asked, so that *away* and *cannot* are told apart | US2.1, US7.1 |
| FR-1710 | For each program that hears events, a person can choose which confirmed address it knows. It goes out as `email` in tokens and events. Needs a fresh sign-in, is told to every address and logged, as the choice for all mails | US5 |
| FR-1711 | A language can be chosen for the account; it goes out as `locale` with the scope `profile`, and with each question on the channel | US6 |
| FR-1712 | At most 4 channels and 32 waiting questions for each program; a message has 256 KiB at most (T28) | a fifth is refused |
| FR-1713 | The channel can carry other questions later without a new endpoint, and each side ignores what it does not know | an unknown message changes nothing |

## Not here

- **Light or dark, and the time zone.** The same kind of value as the language. Next, once a program does something with it.
- **Export and delete my data** in a program: a question over the same channel.
- **How a program is** (version, health): also over the channel, for administrators.
- **One bell and one mail of the day for several programs.** Then contents go through idp, and it needs a say in which programs belong together: news of a product with a domain of its own do not belong into the mail of another one.
- Settings of a program that are not alike in several of them. They belong on its own pages.
