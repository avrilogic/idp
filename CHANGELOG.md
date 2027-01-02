# Changelog

What changed for people who run idp or connect a program. The rules for the numbers: [docu/releases.md](docu/releases.md).

## Unreleased

- **No more single 502 answers behind a proxy.** idp closed a connection after 30 quiet seconds, while nginx keeps it for 60 and now and then sent a request into the closed one. It now waits two minutes.

## 1.5.1 (2026-12-31)

Only for those who run two instances. Changes no tables.

- **When an old state of the machine that writes is started, the other instance takes over by itself every time,** if there is a witness. It could happen that the old one told the witness that it goes on alone,
  a moment before it noticed that its copy has more than it has itself. Nobody was answered with old data, but then nobody was answered at all until somebody ran `take-over`.
  Now it compares first ([how](docu/instances.md)).
- An instance that starts while the other one is silent waits five seconds for it, also after `idp instance alone`.

## 1.5.0 (2026-12-31)

Changes the tables (migration 0028). Version 1.4 runs on them.

- **Several changes come in one mail.** What somebody changes in their account waits until nothing more has changed for three minutes, and is then told in one mail to each address,
  after 15 minutes at the latest. *Administration → Settings* sets the time; with 0 each change has its mail at once, as before. Codes, links, sign-ins with a new browser and
  everything about the machine do not wait ([how](docu/mail.md#several-changes-one-mail)).
- **One address for everything.** Whoever has several can send the mails of idp to one of them and let all programs know it, in one step, on the page where you choose what you are told.
- **A program that shows its news on phones and browsers has a column for it** on the page where you choose what your programs tell you, and says how many devices you have
  signed up there. Signing one up is done in the program itself. It needs idp-kit 1.6; all other programs look as before ([how](docu/notifications.md#in-your-programs)).

## 1.4.0 (2026-12-30)

Changes the tables (migration 0027). Version 1.3 runs on them.

- **What is left of people who were deleted.** idp now remembers the id of every account that it has deleted for good, and knows for each program whether it has cleared up. Where it has not,
  the overview says so after a day, and the page of the program shows since when. For programs that do not say it themselves, such as finished software, somebody looks there
  and ticks it off ([how](docu/programs.md#gone-for-good)).
- **An old backup of a program brings nobody back.** If it names an account that was deleted long ago, idp says again that it is gone, not that it is unknown. That also holds for accounts
  that were deleted before this version.
- **The page no longer promises too much about the address that a program knows.** It said that the program sends its mails there. That is so for accounts that
  idp keeps; an account that is only linked with idp has an address of its own in the program, and that one counts.
- **Handing over to the other instance is not refused by chance any more.** While people were changing things, `idp instance hand-over` could say that the other one
  does not have everything yet, although it kept up. Now it looks again for up to two seconds before it says so.

## 1.3.0 (2026-12-29)

Changes the tables (migration 0026).

- **What your programs tell you can be set in idp**, on the page where you choose it for idp itself: every program stands there with its own kinds, and what you
  change counts there at once. The program keeps its settings and its own page. One that is not reached is grey until it is back. A program needs idp-kit with
  a channel for it ([how](docu/programs.md#settings-on-the-page-of-idp)); all others stand there with a remark.
- **Quiet everywhere** leaves only what is urgent, in idp and in all programs that are reached, and says which were not.
- **Another address for a program**: whoever has several chooses by which one a program knows them, and where its mails go.
- **Your language**: programs that speak it can use it. They get it as `locale` with the scope `profile`, and hear of a change.

## 1.2.0 (2026-12-28)

Changes the tables (migrations 0024 and 0025). Version 1.1 runs on them, so the way back is open.

- **A program can have a role in another program**, for what it does by itself, instead of working there with the key of a person. No secret is carried: it signs with
  the key that it made when it was connected. *Give a role* offers programs under *Who*, its page says what it may do elsewhere and when it last did, and *Why not?* answers for it.
  Both programs need idp-kit 1.2.0, and the one that is called has to let others in ([how](docu/programs.md#a-program-in-another-one)).
- **Rules for *keys and agents* are now for *keys, agents and programs*.** Nothing changes as long as no program has a role in another one.
- **A bell shows what happened** to your account, what an agent asks and, for administrators, what stands still. *Show all* keeps it for 90 days.
- **You choose what comes by mail**: at once, once a day or never, for each kind (*Account → What you are told*). What guards the account always comes at once.
- **Fewer mails without choosing anything.** News of keys and apps comes once a day, and an ordinary hand-over between two instances stands at the bell only.
- **With several addresses, everyday mails go to one of them**, which you choose; before they went to all. What changes the way into your account still
  goes to all.
- **Mails look like idp**, light and dark, on a phone as well. They load nothing from anywhere, and the text version says the same.
- **Several processes at one database send a mail once.** One of them sends, and another takes over within two minutes if it is gone
  ([docu/mail.md](docu/mail.md#one-event-one-mail)).
- **The backup after an update is there again.** An instance that took over the writing and brought the tables up to date in the same second had only the
  backup from before: the one with the new tables was refused, since both had the same name, and came the night after. Now it waits for the next second.

## 1.1.0 (2026-12-28)

- **A key for an agent may have no end**, like one for a script: *No end* under *How long*, also for a key that is there already. 90 days stay what a new key
  begins with, and a day may lie further away than a year. Apps that connect themselves still get an end, after a year at most.

## 1.0.0 (2026-12-27)

The first version with a number. It has run every day since 2026-12-24 with the author's own programs.

- **Accounts**: password, passkeys, codes of an app, recovery codes, Google; invitations and recovery by mail; sessions as a map; a photo; four
  looks in six colours, light and dark.
- **OpenID Connect provider** for finished software: code flow with PKCE, back-channel logout, pushed requests, `private_key_jwt`. Passes the basic
  tests of the OpenID Foundation's suite.
- **Confirmed sign-in** over a second channel, for programs with idp-kit: who is signed out or suspended is out everywhere within about a second.
- **Rights**: programs say what can be done in them; roles, groups and rules; "why may they?"; trying a role with fewer rights.
- **Connecting a program with one line**, or letting it ask; no secret to copy.
- **Accounts from programs** move to idp and back, with their password.
- **Keys for agents and scripts**, less than their owner may; apps with MCP connect themselves.
- **Outposts** put the sign-in before apps that have none.
- **Two instances** with a witness: one takes the place of the other, by command or by itself.
- **Backups** encrypted, with a journal every minute; restore, emergency access, change of all keys.
- **Reports**: *Report a problem* in the user menu goes to [postgate](docu/reports.md), and the answer comes back by mail.
