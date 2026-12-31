# Mail

The module `mail` sends mails over SMTP with STARTTLS, each as text and as HTML. No other
module imports it. What is told to whom, and what people can choose: [notifications](notifications.md).

## Turning it on

| Variable | |
|---|---|
| `IDP_SMTP_HOST` | server with port, e.g. `mx.example.org:587`; empty: nothing is sent |
| `IDP_SMTP_USER`, `IDP_SMTP_PASSWORD` / `_FILE` | the mailbox's login |
| `IDP_MAIL_FROM` | the sender, e.g. `Idp <no-reply@example.org>`; required with a server |
| `IDP_SMTP_PLAIN` | `true` allows a server without encryption; development only |

Without `IDP_SMTP_PLAIN` the server must offer STARTTLS. *Administration →
Settings* shows the server and the sender, never the login, and sends a test
mail.

In development `docker compose up -d mail` starts Mailpit: point the service
at `localhost:1025` with `IDP_SMTP_PLAIN=true` and read the mails on
http://localhost:8025. The API tests do the same (`mailsTo` and `fromMail` in
`webui/tests/api/client.ts`).

## What a mail is made of

A mail is described once, in `Paper` (`server/src/paper.rs`), and written twice: as text and as HTML. So both say the same, and a mail program shows
the one it can (`multipart/alternative`).

| Block | For |
|---|---|
| `Head::Title`, `Head::Code` | what stands on the coloured band: a title, or a code as large as it gets |
| `Text`, `Quiet` | a paragraph, and one in a softer colour |
| `Facts` | names with values: browser, time, address |
| `Quote` | what somebody wrote, with its lines |
| `Things` | several things in one mail: the mail of the day, and several changes |
| `Button`, `Link` | leads to a page; with `Link` the address can be read and copied as well |
| `Warn` | what to do if something is wrong |

The page around them is `paper.html`.

- **Nothing is loaded.** No picture, no font, no style sheet, and no address in a mail tells who opened it. The mark is drawn with a letter and a colour.
- **Whatever comes from outside passes `escape`**: names of programs, keys and browsers, the words of a report. There is no block that takes HTML.
- **For mail programs, not for browsers**: tables, every colour at its element, a width of 560 pixels that shrinks. Outlook shows square corners, and a
  mail program that throws `<style>` away shows the light colours; nothing else is missing then.
- **The colours are those of the theme** petrol, light and dark, as numbers: mail programs know neither `oklch` nor variables. A test computes them from
  `webui/src/themes.css` and fails when they differ.

*Administration → Settings → Send a test mail* shows how it arrives.

## The outbox

```mermaid
flowchart LR
    A[a module] -- its own port --> L[letters.rs<br/>news.rs: the words]
    L --> O[(mails<br/>sealed)]
    O -- at once, then every minute --> M[mail server]
    L -- "changes: into the mail that waits" --> O
```

A mail is written into the table `mails`, sealed like a password, and sent in
the background. If the mail server refuses or is away, idp tries again after 1,
2, 4 … 60 minutes, until the mail is of no use any more:

| Mail | Worth sending for |
|---|---|
| code | 10 minutes |
| link to the way back | 1 hour |
| news about the account | 3 days |
| invitation | 14 days |

## Several changes, one mail

Whoever changes several things in their account does so in a row. So such news wait until nothing more has changed for three minutes, and go out in one mail for each
address. *Administration → Settings → Mails about changes in an account* sets the time: 0 to 10 minutes, and with 0 each goes out at once.

| Waits | Does not wait |
|---|---|
| what somebody changes: password, passkeys, app, recovery codes, addresses, linked accounts, keys, the right to administer | codes, links and invitations; a sign-in with a new browser or in a new place; a password that rests; a recovery code that was used; coming back by mail, a reset, a removed account; everything about the machine and about agents that ask |

- **After 15 minutes it goes out in any case**, counted from its first news. Otherwise somebody in the wrong account could hold up what warns its owner, by changing
  one thing after the other (T15).
- **The addresses are those of the moment.** Whoever takes an address away cannot keep it from hearing what was changed before.
- **It waits as a finished mail.** Each change writes the letter in the table anew, with everything so far, and moves the time when it is due. So a restart loses nothing, and
  whoever sends has nothing to put together. As soon as somebody begins to send it, the next change begins a new one.
- One thing alone looks like it always did. In a mail about several, each says what, when, and what to do about it if that is something special.

The bell shows everything at once. Which news may wait stands in `News::may_wait` (`core/src/account/ports.rs`), how a mail grows in `Service::gather` (`core/src/mail`).

## One event, one mail

Several processes can stand at one database: while a new version takes over, or because somebody started two. Then both see the same mails, and both
notice that the backup is late.

**One sends.** Whoever has a mail to send takes the turn in the table `mail_turns`: its name and a minute, by the clock of the database, since the clocks
of two machines differ. Each mail begins the minute anew. Everybody else leaves it alone, and the one whose turn it is looks once more after each mail,
so it also sends what the others wrote down meanwhile. If it dies, the turn runs out, and the next one that looks (each does once a minute) goes on.
Who ends in the middle of a mail would hold up the others for that minute: so a command waits for its mails for up to 30 seconds, and a service that is
stopped for up to 5.
Codes go before news: the mail that runs out first is sent first.

**An event has a name.** News that several processes can notice carry one, for example `typing wiki 2026-12-28`. Its hash with the address may be there
once. After sending, the mail is deleted and only this hash stays, for 30 days.

**What SMTP cannot promise.** It has no "take this once". If a process dies, or the line is cut, after the mail server took a mail and before idp has
written that down, nobody knows that it arrived. idp then sends it again: a warning twice is better than none. Both have the same `Message-ID`, and some
mailboxes show only one of them.

With [two instances](instances.md) there is a database each, and only the one that writes has turns and mails at all. A mail that was
sent in the second before the other one took over may come twice.

A test with real processes and mail servers of its own holds this (`server/tests/two_processes.rs`): two processes notice one event, and one mail
arrives; the one that sends is killed in the middle of a mail, and the other goes on.

## When mails are written

When somebody signs in with a browser that the account has not seen, they get a mail with
time, browser, network address and a link to their browsers. Not for the first browser of an
account: there is nothing to compare it with. What the browser calls itself is written by
whoever signs in, so only names from a list get into the mail.

Nobody waits for the mail server: by the time, they could tell whether there was
a mail, and so whether there is an account. The program's log names the subject
of a mail that failed, never the address.

**While mail is down, signing in works.** Inviting, codes and links are worth
nothing without the mail, so they ask the mail server first and say that no mail
can be sent. Nothing is left half done.

## Sending from a module

A module that sends mail does not import `mail`. It declares the port it needs, in
its own words, and `server/src/letters.rs` connects it:

```rust
// core/src/account/ports.rs
pub trait Post: Send + Sync {
    /// Tells people about their account; it has happened already.
    async fn tell(&self, t: TenantId, to: Reader, news: News);
    /// Refuses if no mail can go out; asked before what is worth nothing without one.
    async fn ready(&self) -> Result<()>;
    async fn send(&self, site: &Site, to: &str, letter: Letter) -> Result<()>;
}
```

`Reader` is the person with all their addresses. The module says what happened (`News::PasskeyAdded(name)`) and nothing about words, ways or addresses:

| File | Does |
|---|---|
| `server/src/news.rs` | the words for each event, its kind and the name of the event |
| `server/src/letters.rs` | codes, links and invitations; asks [which way](notifications.md#the-ways) news go, and hands them over |
| `server/src/paper.rs`, `paper.html` | how a mail looks |
| `core/src/mail` | turns, tries, what is too old |
| `server/src/mail/{pg,smtp}.rs` | the table, the mail server |
