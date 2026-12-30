# Tenants, accounts and signing in

## Tenants

A tenant is one closed world: its accounts, groups, services, policies, keys
and audit log. One is enough for a house or a company and everything it runs.

| Question | Answer |
|---|---|
| How is the tenant chosen? | by the host name alone, looked up exactly. A tenant has its public name and, for its services, an internal one; both are in the list. An unknown host gets 404. Never by a path or a parameter |
| Why a host per tenant? | cookies, passkeys (relying party id) and the same-origin rule then separate tenants in the browser without a line of code |
| Issuer | `https://<host>`, one per tenant, fixed once the first service or passkey uses it |
| Keys | every tenant has signing keys of its own; a token of one is garbage for the other |
| Rows | every table has `tenant_id`; foreign keys include it, so a row cannot point into another tenant |
| Second net | row level security in PostgreSQL, forced also for the table owner. The transaction helper sets the tenant; if it is missing, the query fails. The database user is no superuser |

**Administrators.** Two kinds, and they do not include each other:

- A **tenant admin** manages the tenant's people, services and policies.
- A **platform operator** creates and suspends tenants and sees health and
  sizes. Operators see no accounts of a tenant. For help, a tenant admin can let
  them in for a limited time, which the tenant's audit log shows.

Whoever owns the machine can read the database anyway. The split protects
against mistakes and stolen operator sessions, not against the owner.

**One person in several tenants** has one account in each. Tenant B can accept
tenant A as an upstream provider, exactly like Google: the account in B is
linked to A's issuer and subject. An account shared by several tenants was
rejected: one of them would own the password, the recovery and the second
factor, and could so take over the person in all others.

## Accounts

```mermaid
stateDiagram-v2
    [*] --> active: with the code that was sent to the address
    active --> suspended: admin, or the owner reports a theft
    suspended --> active: admin
    active --> leaving: delete
    suspended --> leaving: delete
    leaving --> active: restore, within 30 days
    leaving --> [*]: purged
```

Leaving `active` ends every session, code and open sign-in attempt in the same
transaction and queues the events for the services. Administrators do not leave;
somebody takes the right from them first.

**An invitation is no account.** It lies beside the accounts, with an address and
groups, for 14 days. The account begins when somebody types the code that was sent to
the address, together with a name and a password; an address that was never confirmed
belongs to nobody. So a stranger cannot prepare an account under somebody else's address
and wait for the owner (T9): there is nothing yet that could hold their password, their
Google account or their open session. The same goes for a second address of an account.

| To an account comes | with |
|---|---|
| somebody invited | the link from the mail (its secret is behind the `#`, which browsers send nowhere), then the code |
| anybody | the code, if the tenant allows it (*Settings → Anybody may open an account*, off at first). If there is an invitation for the address, its groups count |
| a newcomer with Google | their Google account in place of the password; the code only if Google does not speak for the address |
| the first administrator | the command line |

Whoever asks for a code gets the same answer for every address. That it belongs to an
account already is told after the right code, so only to the reader of the mailbox. Codes
have 8 digits, 10 minutes and 5 tries. The page asks for the code first and for name and password after it; checking
a code early counts as a try unless it is right, and the code is checked again when the account opens; an address gets at most 5 mails an hour with a code
or a link, a network causes at most 30.

| Part | Rule |
|---|---|
| Id | uuid; it is the `sub` in every token, never reused, the same for all services of the tenant |
| E-mail | up to five, one is primary; each was confirmed with a code and is unique in the tenant. People sign in with any of them, and choose [which one gets the mails](notifications.md#several-addresses), and by which one [a program knows them](notifications.md#the-address-a-program-knows) |
| Username | optional, unique, set by an admin only, never given to somebody else. Some programs know people by username and not by e-mail; if people could choose it, they could choose somebody's account there |
| Name | free text of the owner; programs hear it at the next sign-in |
| Language | what the owner chose, as a tag such as `de` or `pt-BR`, or nothing. idp speaks English; programs hear it as `locale` |
| Photo | only the owner sees it, in idp. The browser cuts it to a small square and draws it anew, so nothing of the camera (such as the place) stays in it |
| Groups | in the tenant, flat; they let people into programs, which are told only of the groups that are assigned to them; later also for roles |
| Administrative | somebody is administrative if they manage idp **or** any service. Services report it for the accounts that have signed in there (a change is in the log, with the service), so that the stricter rules below also cover whoever is admin in one program only |

An account is an aggregate: every change of state or factors goes through its
methods, with the rule beside it ("the last way to sign in cannot be removed").

## Ways to sign in

| Factor | Details |
|---|---|
| Passkey | user verification required; the device keeps it with the account, so that people sign in without typing a name; counts as two factors and as phishing-resistant. Relying party id is the tenant's host, not its parent domain: no other subdomain can ask for it |
| Password | at least 15 characters, up to 200 for new ones, no rules about their mix, no expiry. Common pieces (`password`, `12345`, `sommer` …), the address and the name do not count: 8 characters, 5 of them different, must remain without them. argon2id, 19 MiB, 2 passes |
| Authenticator app (TOTP) | second factor; a code counts once |
| Recovery codes | ten, 80 bits each, shown once, each works once; stored as hashes. They come with the first passkey or app and go with the last |
| Google and other providers | OpenID Connect; linked by issuer and subject, never by e-mail ([below](#google-and-other-providers)) |

The strength of a sign-in is handed on as `acr` and `amr`:

| `acr` | Reached with |
|---|---|
| `1` | password, or an upstream provider |
| `2` | password or provider, plus a code from the app or a recovery code |
| `phr` | passkey (the value OpenID defines for phishing-resistant) |

**There are two kinds of accounts, and nothing between them:**

| | Has | Signs in with |
|---|---|---|
| *plain* | a password or a provider | that alone |
| *protected* | also a passkey or an app | the passkey; or password or provider **plus** a code from the app or a recovery code |

The first passkey or app makes an account protected and shows the recovery codes. From
then on the password alone opens nothing, not even if there is only a passkey and no
app. Otherwise the passkey would protect nobody: a fake page would simply ask for the
password. On a foreign computer the phone's passkey works by QR code, or a recovery
code does.

A tenant sets the least for everybody, a service may ask for more (`acr_values`,
`max_age`). **Administrative accounts must be protected**; until they are, the right
rests.

### Google and other providers

An account at a provider stands for the password: it opens a plain account, and for a
protected one it is the first half. Up to five can be linked, under *Account*, after a
fresh sign-in, and the owner gets a mail. The last way to sign in cannot be unlinked.

- **An address links nothing.** Somebody who comes with a Google account that nobody linked
  gets the same answer whether or not the address belongs to somebody here: sign in another
  way and link it.
- **When an address needs no code by mail:** only when the provider speaks for it. Google does
  for `@gmail.com`, and for a company's domain if the token has `email_verified` and
  `hd` is that domain. Everything else, and every other provider, only passes an address on: a
  code goes there first.
- **Whoever comes back by mail has no links any more**, like after a reset: the thief who
  locked the owner out may have made one.
- Which providers there are, whoever runs idp says (`IDP_UPSTREAMS`,
  [configuration](configuration.md)), because idp calls their addresses (T26). Their client id
  and secret an administrator enters under *Settings*, for each tenant.
- A provider that does not answer within 5 seconds is reported on the page; the other ways stay.

What goes on in the browser: it leaves with a state (the attempt, which belongs to this
browser), a nonce and a PKCE challenge, and comes back to `/upstream/callback`, a page of
the web app that hands the code in. To confirm something, that happens in a window of its own, so
that nothing typed is lost.

### Step-up: once more for what matters

Being signed in is enough for everyday things. For something critical the person proves
again that it is them. The usual name is *step-up authentication* (RFC 9470); some call
it sudo mode.

| Level | Opens | Reached by | Lasts |
|---|---|---|---|
| signed in | everyday things | any sign-in | as long as the session |
| **elevated** | what a service or idp calls sensitive: changing factors, administration, an export, a payment | the strongest factor the account has: *plain* types the password again, *protected* uses the passkey or a code from the app | 15 minutes, in this session only |
| **elevated with second factor** | what the service marks so | the same, but a plain account must first add a passkey or the app; the page leads there | 15 minutes |
| **one touch per act** | giving administrative rights, resetting somebody's factors, adding a service, a key of one or a redirect address | the passkey or a new code, for this one act, however fresh the sign-in is | this act |

- It is a sign-in in the same browser, so there is one way to check factors and not two. Whoever is
  signed in needs no password with the code.
- The page says why it asks, and goes on where the person was. What they had typed is kept.
- Nobody suspends themselves or takes the right to administer from themselves: another
  administrator does it. So one always remains.
- It works in a service without idp, too: there the service asks for its own password
  again.
- A thief with a stolen cookie, or somebody at an unlocked computer, stays on the first level.
- The last level exists because of programs: an agent that drives a signed-in browser cannot
  touch a passkey.

**Guessing.** Wrong passwords and wrong codes count together:

- per typed address and client address, 10 in 15 minutes, as in the template (counted by the account,
  "wait" would tell a stranger that two addresses are one person); for codes per account; per client
  address over all accounts (IPv6 by its /64); per service that passes on passwords;
- only a complete sign-in sets the count back. A right password does not, otherwise
  whoever has the password could try codes without end;
- after 100 in a row, password and codes rest until a passkey, a reset or an admin
  turns them on again, and the owner gets a mail. Passkeys go on working;
- a browser that has signed in to this account before counts for itself. So a stranger's
  guesses do not lock the owner out at their own computer.

Unknown addresses take as long as known ones and get the same answer: a decoy is
hashed, and every refusal leaves at a multiple of 500 ms after the call came. At most four
password checks run at once, because each takes memory: a small server can die of eight
at a time.

**Imported hashes** are checked with the parameters they carry, within limits
(argon2id up to 64 MiB and 4 passes, scrypt up to N 2^17), and replaced by our
own at the next sign-in. The upper length limit applies to new passwords only,
otherwise somebody with a very long old one would be locked out.

## Recovery

The mailbox is the weakest key, so what it can open depends on the account:

| Account | "I cannot sign in" |
|---|---|
| plain | link by mail (1 hour, once, opens a page with a button because mail scanners open links), new password, all sessions end, links to Google and every address younger than this one are gone |
| protected | link by mail **and** a recovery code or a code from the app. The password or the Google account is never the second half: then the mailbox would be the second factor |
| protected, and only the mailbox is left | an admin plans a reset (one touch) and names the address that is surely theirs. Mails go to all addresses, and for 24 hours the owner or an admin can stop it. Then passkeys, app, codes, password, the other addresses and the right to administer are gone, and the row *plain* applies |
| administrative | no recovery by mail; the mail says so. Password and recovery code, another admin (the same reset), or `idp account start-over` on the machine, which does it at once, prints a new password, keeps only the address in the command and leaves the right, which rests until there is a passkey or an app |

Somebody who asks for the link learns nothing about the account; the mail does. Until the
button is pressed, the link is not used up. A wrong code counts like a wrong one at the
sign-in.

**A way back leads to a new factor, not to power.** Signing in with a recovery code
or the emergency link counts as the strongest factor for 15 minutes, but only for
changing one's own factors: remove the lost passkey, add a new one. Administration opens
after the new one has been used.

Every recovery and every change of a factor or address sends mail to all addresses, and
says how to undo it. Everything else goes to one, which its owner chooses ([notifications](notifications.md#several-addresses)).

**A removed address opens the way back for 7 more days**, if it had belonged to the account
longer than the primary one. It signs nobody in and nobody else can take it meanwhile. So a
thief who adds an address, makes it primary and removes the old one does not keep the
account. The thief's own address is always the younger one and goes when the owner comes back. For the same
reason, other links to come back that were sent before stop to count as soon as the password is changed
or everybody is signed out.

**Who is suspended or leaves loses the right to administer.** Otherwise letting them in again would give it, without the
touch that giving a right needs.

**Who leaves** can be brought back by an admin for 30 days. Then the account is deleted,
its username is never given to somebody else, and the entries of the audit log stay. Of the person idp keeps only the id: the programs where they
have been have to clear up, and until each of them has, it stays open there ([gone for good](programs.md#gone-for-good)).

## Sessions and devices

Two levels, because "signed in at idp" and "signed in at KataLab" are different
things. KataLab, the author's learning platform, and postgate, his inbox for reports, stand for any service:

```mermaid
flowchart TB
    A[account] --> S1[session at idp<br/>Chrome on Windows]
    A --> S2[session at idp<br/>phone]
    S1 --> K[service session<br/>KataLab]
    S1 --> P[service session<br/>postgate]
    S2 --> K2[service session<br/>KataLab]
    A --> D[session of one service<br/>typed there, nobody<br/>has its token]
    D --> K3[service session<br/>KataLab]
```

- The browser's session at idp is a random token in a `__Host-` cookie, only its
  SHA-256 is stored.
- Every service session has an id (`sid`) that service and idp share.
- *Account → Where you are signed in* shows the tree as a map, every browser a line and every program a
  station with the time, or as a list, and ends any branch. Signing out at a
  service ends that service session, and nothing else if the password was typed there; signing out at idp ends the browser's
  branch; "everywhere" ends all.
- A changed password or removed factor ends all sessions but the current one.
- Who loses access to a service, by leaving a group for example, loses the sessions there
  in the same transaction.

## Machines and agents

Phase [006](../specs/006-machines-and-agents/spec.md), built. For the people who use them and for authors of programs: [agents](agents.md).
A program that works for itself, with nobody in front of it, is no key: it gets [roles of its own](permissions.md#programs-in-the-copy).

A **key** works in place of one person. It has a name, a limit for each program, an end and a secret. Its rights are the owner's
rights **and** its own limit, never more, asked anew each time. What only a person may do is marked in the manifest
(`person_only`), an idea that proved itself in edgegate, the author's reverse proxy ("only a signed-in user").

```mermaid
flowchart LR
    P[Ada] -- makes --> K[a key<br/>for a script or an agent]
    P -- says yes to --> C[a connection<br/>of an app, over OAuth]
    K & C --> L[limit per program:<br/>look · look and change · single things]
    L -- in the bundle, as a hash --> S[program]
    A[agent] -- asks for more --> W[wish] -- Ada says yes --> L
```

| | Decided | Why |
|---|---|---|
| Kinds | *agent*: decides by itself what it does. *Script*: does tomorrow what it did today | the log and the owner's list say which one it was |
| End | 90 days to begin with. *No end* is there to choose, for both kinds; the connection of an app ends after a year at most | keys that run out unnoticed stop several programs at once. An app is connected again with one click, a key has to be carried to where it is used |
| A connection of an app | is a key too, for one program, with a secret that changes by itself | one list, one way to check, one way to end it |
| Limit | *look*, *look and change* or single actions by name. What manages only by name, `person_only` and what wants a proof never | a new version of a program can bring actions to a key, but none that manages |
| Making one, letting it do more, a new secret, connecting an app | wants a sign-in of the last 15 minutes, and its owner is told: in idp, and by mail once a day or at once. Nobody can switch the mail off | T32, T58 |
| Letting it do less, ending it | at once, without that | nobody should hesitate |
| New secret | the old one ends at once, or works for another day | nothing stands still while it is replaced |
| Suspended, or no longer let into a program | the keys rest, and come back with the account | they are the same person's |
| New password by recovery, or everything set back by an administrator | **all keys are gone** | somebody else may have made them. An ordinary change of the password leaves them, like passkeys |
| Over by date | stays in the list for 30 days, can be given a later end | |
| An app that shows an old secret, or goes on with two | its connection ends and the owner gets a mail (T57) | either the app or a thief has the newer one |

- Whoever administers sees the keys of a person and those that work in a program, and can end them. They cannot make any for others.
- In the log they are entries of their owner that name the key (`agent:<id>`).
- Keys that a service has issued itself stay valid there. They end with the account, because the event "account disabled" reaches the
  service, and they obey the same time limits as sessions while idp cannot be reached
  ([freshness](confirmed-sign-in.md#when-the-channel-is-down)).

## Audit log

Every sign-in (also failed), every change of accounts, factors, services,
policies and settings: when, who, through which service, from where, what. Settings,
roles and redirect addresses with old and new value; of secrets, names and
e-mail addresses only that they changed.

- It is written in the same transaction as the change. No entry, no change.
- People appear as account ids. When an account is purged, the entries stay and point to
  nobody.
- Rows are never changed; a trigger refuses it. Once a minute a job seals the new
  entries: a hash over them and the seal before. (A chain from entry to entry would make
  every sign-in wait for the one before.)
- In the same minute, the new entries and their seal are copied to the backup machines,
  encrypted, where idp can add but not change. So whoever takes over idp later cannot
  rewrite the past unseen, and a restore knows what was ended after the backup
  ([operations](operations.md#backup-and-restore)).
- 400 days, then the oldest are dropped, with the last dropped seal kept.
- People see their own entries, tenant admins those of the tenant.
