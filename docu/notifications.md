# Notifications

What people are told about their account, about their agents and, if they administer, about idp: in a list behind the bell, and by mail. Each of them
chooses which way something takes, in idp and in the programs they use, on one page. How a mail is made and sent once: [mail](mail.md).

## For you

- **The bell** shows how many are new. *Mark all as read* sets it back, or press an entry. What waits for an answer (an agent asks you for something)
  stays on top until it has one.
- **All of them**: *Show all* below the list. They stay for 90 days; the [log](accounts.md#audit-log) goes further back.
- **What comes, and how**: *Account → What you are told*, or the sliders in the list. The [programs you use](#in-your-programs) stand there as well.

## The ways

| Kind | In idp | By mail | Without a choice |
|---|---|---|---|
| The way into the account changed: password, passkeys, app, recovery codes, addresses, links, the right to administer | always | **always, at once** | |
| Somebody signed in with a new browser, or typed the password in a new place | always | **always, at once** | |
| To administrators: a command at the machine itself, many wrong passwords through a program, an instance that took over by itself | always | **always, at once** | |
| Keys and apps | can be left out | at once, once a day | once a day |
| An agent asks | can be left out | at once, once a day, never | at once |
| Answers to reports | can be left out | at once, once a day, never | at once |
| To administrators: something stands still (backup, journal, disk, second instance, witness) | can be left out | at once, once a day | at once |
| To administrators: somebody handed the work to another instance | can be left out | at once, once a day, never | never |

*At once* means a few minutes for what somebody changes in their account: several changes in a row come [in one mail](mail.md#several-changes-one-mail).

Codes and links that somebody asks for are no notifications. They always come, and stand in no list.

**Nobody can switch off what guards the account**, neither on the page nor by a call: whoever got into it would do that first (T15). The rule is in
`Kind::mails` (`core/src/notification/ways.rs`), and what is stored is read through it, so an old choice cannot allow more.

*Only what is urgent* is the choice of whoever chose nothing: the last column. *Everything by mail* sends all at once. Changing one row leads to
*My own choice*.

**The mail of the day** goes out after 6:00 UTC with everything that waits for it, one for each address. If nothing happened, none comes.

## Several addresses

An account has up to five addresses, for example one of its own and the one of a linked Google account. Sending everything to all of them doubles the
mails; sending everything to one makes a thief in that mailbox the only reader. So it depends on what happened:

| What | Goes to |
|---|---|
| The way into the account changed, or was opened with a linked account | **every confirmed address**: the mailbox that somebody else reads may be the one that was chosen |
| Everything else | the address that was chosen for mails. In the beginning it is the primary one |
| A kind with an address of its own | that address. The choice shows as soon as there is more than one address |

- Choosing another address for mails needs a fresh sign-in, stands in the log and is told to every address: it decides who hears of the next thing.
- An address that is removed is chosen no more; its mails go to the one for all mails, and without that to the primary one.
- Programs do not learn of it. They know people by the primary address, or by [the one chosen for them](#the-address-a-program-knows).

## In your programs

Programs have news of their own: a comment, a finished job, a full notebook. Each has its own page for what comes and how, and that stays. The page in idp
shows the same settings of every program somebody uses, one below the other, and changes them there.

- **Nothing is kept in idp.** It asks the program when somebody opens the page, and the program decides: what it refuses, for example to switch off what
  guards an account, is refused here in its words.
- **A program that is not reached** is grey, and nothing of it can be changed until it is back. What it tells people goes on as before.
- **Quiet everywhere** sets *Only what is urgent* in idp and in every program that is reached, and says which were not. It does not follow later: a program
  that was away keeps what it had.
- **Phones and browsers.** A program can show its news there as well, also when no page is open. Then a column says which kinds do, and a line how many devices
  somebody has signed up. That is done in the program: a browser asks for each address by itself, and idp learns the number and nothing else ([019](../specs/019-devices-of-programs/spec.md)).
- **A program that cannot be asked** stands there with that remark. It needs idp-kit with a [channel](programs.md#settings-on-the-page-of-idp).

### The address a program knows

Programs get the primary address. Somebody with several can choose another one for a program, as long as it follows changes (it hears events). From then on
this address is `email` in its tokens and events. It needs a fresh sign-in and is told to every address, like the address for mails.
If the address is removed, the program gets the primary one again.

What the program does with it is its own matter. An account there that idp keeps takes the address over, and its mails go there. One that is only linked with
idp usually has an address of its own, and keeps it. idp cannot tell the two apart, so the page says that such an address counts.

**One address for everything** does both: the mails of idp go there, and every program that follows changes knows it. That is one confirmation, one entry in the log and one
mail. The page says before which programs take no address from idp and stay as they are. A program that comes later knows the primary address again.

### The channel

```mermaid
sequenceDiagram
    participant P as Program
    participant I as idp
    participant B as Page in idp
    P->>I: Open (token with the scope channel), then hello: "ask me about notifications"
    I->>P: welcome
    B->>I: how does Field Notes tell me things?
    I->>P: question 7: account x7f…, language de
    P->>I: answer 7: its kinds, in its words
    I->>B: the same, cut to a sane size
    Note over P,I: a beat every 20 s. After 60 s of silence it counts as gone
```

The program opens it and keeps it open, so it needs no door that idp could reach. It is one two-way stream of Connect RPC at the internal address
(`ChannelService.Open`, HTTP/2). The token lasts ten minutes; then idp ends the stream, and the program opens the next one before anybody notices.
An answer has three seconds. Details and limits: [the contract](../specs/017-settings-of-programs/contracts/channel.md).

Signing out everywhere does **not** use it. That is a standard with a memory of its own ([the stream of events](confirmed-sign-in.md#the-stream)) and must
work while a program is away.

## How it works

```mermaid
flowchart LR
    M[a module<br/>account, agent, report …] -- its own port --> L[letters.rs<br/>news.rs: the words]
    L -- "which way?" --> N[notification<br/>kinds, choices, list]
    L -- at once --> O[(outbox)]
    N -- once a day --> O
    N --> B[bell and page]
    A[agent: what waits] -. asked when somebody looks .-> N
```

- `core/src/notification` knows no mail and no address: `ways.rs` holds the kinds and what may be chosen, `mod.rs` the list and the mail of the day.
- `server/src/news.rs` turns what a module says into words: a title, one sentence, a page, a kind. `letters.rs` asks for the way and does what it says.
- **What waits for an answer is not copied.** The list asks the module where it waits, so it is gone everywhere as soon as it is answered.
- **An event that several processes notice** has a name, such as `typing wiki 2026-12-28`. It stands in a list once and goes to an address once
  ([mail](mail.md#one-event-one-mail)).
- **An open page asks for the number every minute.** That is no use of the session: `access::BY_ITSELF` names this call, and a session ends after
  14 days without its person, however long a window stood open.
- A restored backup brings the choices back. The list itself is not in it.

**A new kind** needs a line in each function of `Kind`, one in `write_kind` of `server/src/notification/rpc.rs` and in `proto/idp/v1/notification.proto`, and its words in
`webui/src/lib/notifications/kinds.ts`. The compiler and the tests name what is missing.

**Another way**, such as push to a phone for what idp itself tells, is a field of its own in `Way`, a list of devices and a sender beside the outbox. It is not built.
The column for it is there: programs that show news on devices have it.
