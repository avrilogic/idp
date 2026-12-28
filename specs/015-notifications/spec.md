# Notifications

**Feature**: `015-notifications` | **Created**: 2026-12-28 | **Status**: built, not released

**Input**: Jean, 2026-12-28: mails that look good, made from templates; people choose what comes and on which way; it has to work with several
processes, of which only one sends, so that an event does not arrive twice. The same module goes into the template afterwards.

How it works: [docu/notifications.md](../../docu/notifications.md). How mails are made and sent: [docu/mail.md](../../docu/mail.md). How it was built: [plan](plan.md).

## Every mail before this

Read from `letters.rs` on 2026-12-28. Each went to every confirmed address of the person, unless it says something else.

| Mail | When | Kind |
|---|---|---|
| Your invitation to … | an administrator invites somebody; to that address | letter |
| … is your code for … | signing up, proving an address; to that address | letter |
| Your way back to … / About your account at … | *Cannot sign in?*; to that address | letter |
| Somebody signed in with a new browser | a sign-in with a browser that the account has not seen, except the first | account |
| Somebody typed your password in a new place | the password typed in a program, from a network that is new | account |
| Your password was changed, removed, switched off | changed here or in a program; removed; 100 wrong ones in a row | account |
| Your account has a new password | set with a link by mail | account |
| A passkey, an app, an address, a linked account was added or removed; the primary address changed | in the account | account |
| New recovery codes; one was used | in the account; at a sign-in | account |
| Your ways to sign in will be, stay, were removed | a reset is planned, stopped, done | account |
| An account now belongs to yours; one leaves yours | a program hands an account over, or takes it back | account |
| You are an administrator now, are none any more | the right changes | account |
| Your account was removed | by oneself or by an administrator | account |
| A key was made, may do more, has a new secret; an app was connected | in the account, or by the app | keys |
| The connection of an app was ended | an old secret of it came back | account |
| An agent asks you for something | it wants to do what it may not | asks |
| An answer to what you reported | the operator writes back | answers |
| Emergency: … | a command on the machine; to every administrator | machine |
| Many wrong passwords came through a program | 100 within an hour; to every administrator | machine |
| The backup, the journal is late; the disk is nearly full; the second instance is missing, the witness is silent, a stranger wanted to be it | once a day as long as it is so; to every administrator | stands still |
| Another instance writes now | handed over by a person, or taken over by itself; to every administrator | instance |
| idp has no copy at the moment | the other instance does not answer; to every administrator | stands still |
| Test mail | *Administration → Settings*; to the address typed there | letter |

## User stories

### US1 A mail that one likes to read, and can trust (P1)

1. **Given** a mail server, **when** idp writes any mail, **then** it has one part in plain text and one in HTML, and both say the same.
2. **Given** a mail program without HTML, **then** nothing is missing in the text: every link and every code stands in it.
3. **Given** a name of a program, key or browser with characters of HTML, **then** they are shown as they are, and make nothing.
4. **Given** the mail is opened, **then** nothing is fetched from anywhere.
5. **Given** a dark mail program, a narrow telephone, Outlook without `<style>`, **then** every text can be read and every button pressed.

### US2 One event, one mail (P1)

1. **Given** two processes at one database, **when** both notice the same event, **then** one mail arrives.
2. **Given** one of them is sending, **when** the other has a mail to send, **then** the first sends both.
3. **Given** the one that sends dies in the middle, **then** the other one takes over within two minutes and nothing is lost.

### US3 What happened, in idp itself (P2)

1. **When** something happens that a person is told of, **then** it is in a list behind a bell, which shows how many are new.
2. **When** they open an entry or press *Mark all as read*, **then** it counts no more. What waits for an answer stays until it has one.
3. **Given** nothing or very much has happened, **then** the list is still good to read, on a telephone as well.

### US4 Choosing what comes, and how (P2)

1. **When** somebody chooses for a kind *once a day* or *never*, **then** no mail of this kind comes at once any more.
2. **Given** a kind that guards the account, **then** nobody can switch its mail off, neither on the page nor by a call.
3. **Given** somebody who never chose anything, **then** they get fewer mails than before, and none of those that guard the account is missing.

### US5 Several addresses (P2)

Jean, 2026-12-28, on the draft: an account often has more than one address, if only because Google is linked.

1. **Given** two addresses, **when** a key is made, **then** the mail goes to the one that was chosen for mails, and not to both.
2. **Given** two addresses, **when** the way into the account changes, **then** both get the mail.
3. **Given** more than one address, **then** each kind can have its own; with only one, the page does not speak of it.
4. **When** a chosen address is removed, **then** its mails go to the one for all mails, or to the primary one.

## Requirements

- **FR-1501** Every mail is `multipart/alternative`, text first. Both parts come from one description of the mail, so they cannot differ.
- **FR-1502** No picture, font, style sheet or script is loaded, and no address in a mail tells who opened it.
- **FR-1503** Whatever is put into HTML is escaped in one place; there is no way to put HTML in from outside of it.
- **FR-1504** At any time one process at most sends for a tenant. Who does is written in the database, for a minute at a time by the clock of the database.
- **FR-1505** News that several processes can notice carry the name of their event. The same name goes to the same address once.
- **FR-1506** What was sent leaves nothing behind but the hash of its event, for 30 days.
- **FR-1507** A mail that is sent again after a crash has the same `Message-ID`.
- **FR-1508** Codes, links and what guards the account come by mail at once and always.
- **FR-1509** A way is a value of its own per kind, so that another one (push) is one more value and no new page.
- **FR-1510** What changes the way into the account, or opened it with a linked account, goes to every confirmed address. Everything else goes to one.
- **FR-1511** Choosing the address for mails needs a fresh sign-in, is logged, and is told to every address.
- **FR-1512** What an open page asks by itself does not keep a session alive.
- **FR-1513** A previous version of idp runs on the new tables (FR-1309).

## What cannot be promised

SMTP has no "take this once". If a process dies, or the line is cut, after the mail server took the mail and before that is written down, nobody knows
that it arrived. idp sends again then: an alarm twice is better than none. With the same `Message-ID`, some mailboxes show it once.

## Not here

- Push, chat and SMS. The ways are made so that they can follow.
- Templates that an operator edits: a mistake in one would show when somebody waits for a code.
- News that programs send through idp.
