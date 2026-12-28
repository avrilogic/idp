# Running it

## Nothing that repairs idp may need idp

```mermaid
flowchart BT
    HW[Hypervisor, network, DNS<br/>own local logins] --> EG[reverse proxy<br/>own accounts, own keys]
    HW --> SSH[SSH to the machines<br/>keys]
    EG --> IDP[idp]
    GIT[Gitea or the like, with the images<br/>idp login + a local admin<br/>+ SSH keys] -. image .-> IDP
    IDP --> SV[services]
    PW[password safe<br/>own master password] -. sealing key,<br/>recovery codes .-> IDP
```

An arrow means "is needed by". The rule is checked by a list, not by hope:

| Must go on without idp | How |
|---|---|
| Reverse proxy, and whatever rolls out programs (here edgegate, the author's) | keeps its own accounts and keys. Signing in through idp may come as an *additional* way, never the only one |
| SSH, hypervisor, router | local |
| Gitea | a login through idp is fine; one local admin and SSH keys stay |
| Password safe | never behind idp; it holds what is needed to restore idp |
| Mail | mailboxes keep their own passwords. idp needs mail for confirmation and recovery only; without mail, signing in works |
| Every own service | `create-admin --for 24h` on its machine makes a local account that ends by itself |

A yearly drill: idp switched off for an hour, every line of this table tried.

## Where it runs

One container and a PostgreSQL of its own. Two places are possible, and the program is the same in both:

| | For | Against |
|---|---|---|
| on a machine with other services | nothing to set up and maintain | it shares a kernel and a Docker daemon with them: whoever breaks out of one of them has idp, too |
| on a small machine of its own | only a hole in idp itself counts | one more machine |

Either is fine ([D2](design.md#decisions-that-are-jeans)); only a CI does not belong beside it, because its jobs often reach the Docker daemon (E10).
It can move later: backup, restore, two addresses, since both names belong to idp alone.
In: HTTPS from the proxy's nodes, HTTPS on the internal address from machines with services. Out: mail, Google,
its backup.

**Whoever can replace the program is root here.** That is easily forgotten, because it happens
elsewhere: in the CI, in the image registry, in whatever rolls out images. Therefore

- no automatic rollout and no trigger on a new package. A new version comes by hand, named by its digest;
- the image is built on the computer of whoever releases it, not in the CI, since any project's build job there may be
  able to push an image under idp's name or change what others build;
- only an image whose digest is signed with the release key is rolled out, and the command that does
  it checks that (`scripts/release.mjs`, [steps](deployment.md#a-new-version)). The key is neither where the code lies nor in the CI;
- the system that deploys it, and everybody who may change deployments there, count as administrators of idp.

Two addresses, one idp:

| | For | Certificate |
|---|---|---|
| `https://id.example.org` | browsers, finished software | public CA |
| an internal name | everything own services and outposts ask for themselves; no pages, no sign-in | idp's own small CA |

The second one is what makes the second channel independent of whoever sits on the
way in from the internet. So nothing stands before it: idp ends TLS there itself, with a certificate from a
CA that it made for this one name at setup (`idp backchannel ca` prints it). Each service gets this
CA by hand when it is registered and trusts no other there. A reverse proxy, the LAN's CA or
a forged DNS entry can then interrupt the channel, but not take idp's place. In all tokens and events, and
as the audience of a service's own signature, idp keeps its public address as name (FAPI 2.0, 5.3.2.1).

With [two instances](instances.md) all of this exists twice, and whoever has root on one of the two machines has idp. What takes over when,
and what to do: [deployment](deployment.md#a-second-instance).

A new version replaces the container; the few seconds are covered by the services' copies and
by polls that reconnect after a random delay of up to 3 s. Database changes are written
so that the version before still runs on them.

## Emergency

On the machine, as root, without the web app. Each command writes to the audit log and
mails all admins.

| Command | For |
|---|---|
| `idp emergency sign-in --email …` | prints a link for one administrator, 15 min, once |
| `idp emergency end-sessions --all` | everybody out, everywhere |
| `idp account suspend \| unlock-password \| start-over --email …` | one person; `start-over` takes away every way to sign in and prints a new password |
| `idp client remove --id …` | one program is gone: no codes, no events, no bundle. It stands in the log; there is no mail |
| `idp keys rotate --now` | a signing key is stolen |
| `idp seal rotate` | the sealing key is known to somebody |
| `idp restore …`, `idp restore --open` | from a backup, begins a new epoch; opens sign-in after an admin has seen the list |

Every command wants `--host`, the address of the tenant; `idp seal rotate` does all tenants.

**The link** is spent by the button on its page, not by opening it. It signs in without any factor and is
good for exactly one thing: changing one's own. Administration opens once the new passkey or app was
used. Somebody who only has the link and no device gets no power from it, and all
administrators know that it was made.

If the machine itself is lost, there is the backup; if idp is lost for good, every service has
the command to take its accounts back ([undo](services.md#undoing-it)).

## Keys

| Key | Kept | Changed |
|---|---|---|
| ID tokens (ES256; RS256 for software that needs it), per tenant | database, sealed | every 90 days by itself: published 7 days before use, removed one day after the last token |
| Events, per tenant (rights need [no key](permissions.md#where-it-is-decided) for now) | database, sealed; each published in its own key set | the same |
| Sealing key (AES-256-GCM) | a file that only idp may read; second copy in the password safe, **never in a backup** | by command ([steps](#keys)); every sealed value names its key |
| CA of the internal address | database, sealed | its certificate every 90 days by itself; the CA by command, with old and new side by side in the services |
| Release key | with the person who releases | rarely |
| Key of a service | with the service; idp knows only the public half | two may be valid at once, so it can be changed without a gap |
| Backup key | private half in the password safe only | rarely |

Sealed means: AES-256-GCM, and tenant, account and kind of the value are bound in, so that a
sealed password hash cannot be copied to another account. Sealed are password
hashes, TOTP seeds, upstream secrets and private keys. Tokens and codes are random and stored as
SHA-256 only.

**Changing the sealing key:**

1. `idp seal new-key` prints a line. It goes to the **top** of the file; the old line stays below it.
2. Start idp again: it seals with the new key and still opens what the old one sealed.
3. `idp seal rotate` seals everything else anew and says so in the log and to all admins. It
   refuses to call it done while something still writes with the old key.
4. Take the old line out and start idp again. It does not start as long as anything needs a key that is not
   in the file, and names it.

If the key was stolen together with the database, this alone does not help: what it protected is
known. Then also `keys rotate --now`, new secrets at Google and the mailbox, and new passwords.

**Emergency change of a signing key:** `--now` publishes the new one and removes the old one in the
same moment. Tokens on their way fail, sessions live on, because sessions do not depend on
signatures. The kit asks for the key set again when it sees an unknown key, at most
once in 10 s.

## Backup and restore

- Every night after 2:00 UTC, and before a new version changes the tables, idp writes a **backup** into the folder
  `IDP_BACKUP_DIR`: one file, encrypted with `age` to the public backup key (post-quantum, since a stolen file can be
  kept for years). 30 daily ones stay, and the first of each month for a year.
- A backup is named after its second. If there is one of this second already, the next one waits until the second is over.
- **Every minute the journal**: the new audit entries with their seal, a file of its own each time, encrypted
  to the same key. It stays for 35 days.
- **Two other machines fetch the folder**; idp has no access to them. So whoever has taken over idp's
  machine can stop the backups, but not change or delete what was fetched. Each of them complains when nothing new
  has come (`deploy/fetch-backup.sh`, [deployment](deployment.md#fetching-the-backups)), and keeps the first of each month for a year.
- idp reads with its own user, tenant by tenant, in one snapshot of the database. A user that may read
  everything, as `pg_dump` would need it, does not exist. The rows of each table are counted and compared.
- Not in it: sessions, codes, tokens, signing keys, mails, invitations. A restore drops them anyway.
- The sealing key is not in it. Dump and sealing key together are idp; they must never lie in
  one place. A backup of the whole virtual machine holds both: only encrypted, to a key that is not on the
  hypervisor, or not at all.
- After `idp seal rotate`, the old sealing key stays in the password safe, with its date, as long as
  a backup needs it: 12 months.
- idp shows the age of the last backup, and mails if it is older than 36 hours.
- A restore on an empty machine is tried before phase 1 counts as done, and twice a year after that.

**A restore brings back what was already gone**: a suspended account, a removed passkey, the thief's
session, a signing key that was dropped because it was stolen. That is its dangerous part. So `idp restore`

1. begins a new `epoch`. There are no sessions, codes and attempts in a backup, nor signing keys: idp
   makes new ones at its start;
2. reads the journal and ends again what was ended after the backup: accounts, factors, addresses,
   Google links, recovery codes, memberships and rights, keys and redirect addresses of services, keys of agents. A password that
   was changed since does not count in its old form; its owner chooses a new one by recovery. Of the
   recovery codes all go if one was used, since the log does not say which. The entries themselves come
   back into the log, so it is whole and its seals can be checked. Apps that connected themselves are not in a backup: their
   owners say yes once more. A key of an agent that was changed or got a new secret since is gone, too, and listed as lost;
3. lists what was added since and is lost: accounts (by their id, the journal has no names), passkeys, services;
4. keeps sign-in closed until an admin has seen this list and opens it;
5. asks all services for a [comparison](confirmed-sign-in.md#after-a-gap). Accounts they know and idp does not are
   listed. A service never says which id somebody has: the account gets its old one back only if the
   journal names it too, and its owner proves both sides again as in a [move](services.md#the-move).

Without a journal, the command says so and names the hour of the backup. Then somebody has to look through
people and programs before opening. It says the same if no file in the folder goes with this backup: a restore begins a new
`epoch`, and the files of another one do not count.

**If the journal has nothing newer than the backup**, the command says that, and names the newest file it found. Either nothing
happened after the backup, or the newest files are missing; idp cannot tell which. idp writes a file within a minute after
anything happens, also after a sign-in. So compare with the folders the files came from: if one has a `journal-….age` with a later
time than the backup, restore again with it. If none has, and the last fetch before idp stopped went through, at most the last
minutes are missing.

```sh
idp restore --from backup-2026-12-24T02-00-07Z.age --journal . --key -   # reads the private key from the input
idp restore --open                                                       # after reading the list
```

It wants an empty database and the sealing key file. Until `--open`, idp answers 503 to everybody. The
data goes in with the tables as they were at the time of the backup, and is brought up to date then; a
backup of a newer idp is refused.

## Speed

Measured on 2026-12-24 with the release image on a desktop PC, with 1,000 accounts, 1,000 browsers and 5,000 sessions of programs:

| | |
|---|---|
| Signing in with a password, hash included | 30 ms, 95 % under 41 ms |
| A page asks who is signed in | 3 ms |
| 200 clients at once open 20,000 sign-ins | 1,900 a second, none refused |
| 100 clients at once type 600 wrong passwords | half a second to one second each; four are checked at a time |
| Everybody else meanwhile | 6 ms, 95 % under 30 ms |
| Memory | 4 MB after the start, 122 MB after both floods |

## What is watched

In *Administration → Health* and as numbers on `/metrics`, which answers at the [internal
address](configuration.md#internal-address) only:

| | Late when | Name in `/metrics` |
|---|---|---|
| Backup | older than 36 hours | `idp_backup` |
| Journal: entries of the log that are not in it yet | the oldest is older than 1 hour | `idp_journal` |
| The disk that the backups lie on, in per cent | 85 % full | `idp_disk` |
| Letters that wait | one was refused 3 times | `idp_mail` |
| Programs that have not heard of a sign-out | one did not answer 3 times | `idp_logouts` |
| Signing keys | the change is a day overdue | `idp_keys` |
| Password checks that wait for a turn | | `idp_passwords` |
| Failed sign-ins of the last hour | | `idp_refused` |
| Programs that ask for [events](confirmed-sign-in.md#the-stream) go on asking | nothing heard for 10 minutes | `idp_events` |
| With two instances: the other one has every change | not for 10 minutes | `idp_copy` |
| With two instances: the witness answers | not for 10 minutes | `idp_witness` |
| With two instances: somebody else came to the port between them | since idp was started | `idp_stranger` |

Each has `…_late` (0 or 1) as well, and `…_timestamp_seconds` where there is a time. A late backup or journal, and a disk that fills up,
is also mailed to every administrator, once a day until it is good again. If idp does not run at all, it cannot
write either: the machines that [fetch the backups](#backup-and-restore) notice that.

Sign-ins that failed with "not confirmed" and missing event numbers (somebody else reads with this key) are seen by the program,
which writes them into its log ([confirmed sign-in](confirmed-sign-in.md)). Where the database lies on another disk than the backups, something else has to watch
that one.
