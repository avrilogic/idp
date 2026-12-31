# Feature Specification: One mail for several changes

**Created**: 2026-12-31 · **Status**: built in 1.5.0 · **Needs**: [015](../015-notifications/spec.md), [017](../017-settings-of-programs/spec.md)

**Input**: whoever has six programs and chooses another address for each of them gets six mails within two minutes, at every address. Two things are wanted: idp waits a little,
for a time that an administrator sets, and tells everything in one mail. And one address can be chosen for all programs at once.

[Plan](plan.md). In the examples Ada uses *Field Notes* and *Digest*, which follow a change of address, and *Lending Library*, which does not.

## In short

- What somebody **changes** in their account waits until nothing more has changed for three minutes, and goes out in one mail. After 15 minutes it goes out in any case.
- How somebody **got in**, and what is **asked for** or **lost**, does not wait: a sign-in with a new browser, a code, a link, a planned reset, everything about the machine.
- *One address for everything* sends the mails of idp to one address and gives it to all programs that take one from idp. It is one change, one confirmation and one mail.

## User Scenarios & Testing

### User Story 1 - Several changes, one mail (Priority: P1)

1. **Given** Ada has two addresses, **When** she chooses the second one for Field Notes, and a minute later for Digest, **Then** no mail comes at first.
2. **When** three minutes have passed since then, **Then** each of her addresses gets one mail. It names both changes with their time, and says what to do if it was not her.
3. **Given** she changes one thing only, **Then** the mail is the one that always came, three minutes later.
4. **Then** the bell shows each of them at once.

### User Story 2 - Nobody can hold up the warning (P1)

1. **Given** somebody else sits at Ada's account and changes something every minute, **Then** the mail goes out after 15 minutes, and what comes after it is told in the next one.
2. **When** they take an address of hers away meanwhile, **Then** that address still gets what was changed before, and that it was taken away.
3. **When** they sign in with a browser that the account does not know, **Then** that mail does not wait.
4. **When** idp is stopped in those minutes, **Then** the mail goes out after it is back.

### User Story 3 - One address for everything (P1)

1. **When** Ada chooses her second address under *One address for everything*, **Then** idp says before that its mails go there, that Field Notes and Digest know her by it, and that Lending Library stays as before.
2. **When** she confirms, **Then** all of it is changed at once, and one mail to each of her addresses says so.
3. **When** she chooses another one for Digest later, **Then** the page says that idp and her programs use different ones.

### User Story 4 - How long (P2)

1. **When** an administrator chooses five minutes under *Administration → Settings*, **Then** mails wait for five, and the log says who changed it.
2. **When** they choose *At once*, **Then** each change has a mail of its own again, without waiting.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-2001 | What waits is written down in one place, for every kind of news. Only what somebody changes in an account may wait | US1, US2.3 |
| FR-2002 | A mail goes out when nothing was added to it for the time that is set, and 15 minutes after its first news in any case | US1.2, US2.1 |
| FR-2003 | There is one for each person and address. The addresses are those of the moment of the change | US2.2 |
| FR-2004 | What waits is in the database, sealed like every mail. A restart loses nothing, and two processes write into the same mail | US2.4 |
| FR-2005 | A mail about several things says of each what a mail of its own would say: what, when, and what to do about it if that is something special | US1.2 |
| FR-2006 | The time is a setting of the tenant: 0 to 10 minutes, three to begin with | US4 |
| FR-2007 | One address for everything is one act with a fresh sign-in, one entry in the log and one mail. It does not touch programs that take no address from idp, and it says which | US3 |

## Not here

- **An address for programs that come later.** They know the primary one, as before. Whoever wants another one everywhere makes it the primary one.
- **Mails of the programs themselves.** Each program sends its own.
