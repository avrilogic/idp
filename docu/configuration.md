# Configuration

Everything comes from the environment. A wrong value stops the start instead
of being ignored.

| Variable | Default | Meaning |
|---|---|---|
| `IDP_DATABASE_URL` / `_FILE` | required | `postgres://user:password@host:5432/idp` |
| `IDP_ADDR` | `:8860` | address and port to listen on |
| `IDP_INTERNAL_ADDR` | empty | address and port for programs, e.g. `:8861`: idp ends TLS there itself ([below](#internal-address)). Empty: there is none |
| `IDP_SEALING_KEY_FILE` | required | the file with the [sealing keys](#sealing-key) |
| `IDP_PLAIN_HTTP` | `false` | cookies without `Secure` and without the `__Host-` prefix, `http://` in the address programs see; for development only |
| `IDP_TRUST_PROXY` | `false` | take the client's address from the last `X-Forwarded-For` entry; only behind a proxy that sets it. Behind a proxy without it, all people count as one address and lock each other out |
| `IDP_SMTP_HOST` | empty | mail server with port, e.g. `mx.example.org:587`; it must offer STARTTLS ([mail](mail.md)) |
| `IDP_SMTP_USER`, `IDP_SMTP_PASSWORD` / `_FILE` | empty | login at the mail server |
| `IDP_MAIL_FROM` | required with a mail server | sender, e.g. `Idp <no-reply@example.org>` |
| `IDP_SMTP_PLAIN` | `false` | allow a mail server without encryption; development only |
| `IDP_UPSTREAMS` | `Google=https://accounts.google.com` | other services that tenants may let people sign in with, `Name=issuer`, separated by commas; idp calls these and no others. Empty: none ([accounts](accounts.md#google-and-other-providers)) |
| `IDP_BACKUP_DIR` | empty | folder for [backup and journal](operations.md#backup-and-restore), on a volume; needs the key below. Empty: there are none |
| `IDP_BACKUP_KEY` / `_FILE` | empty | the public half of the pair that `idp backup new-key` prints (2000 letters, so rather a file). The private half goes into the password safe and nowhere else |
| `IDP_POSTGATE_URL`, `IDP_POSTGATE_KEY` / `_FILE` | empty | the inbox for [reports](reports.md) and its key. Empty: nobody can report anything here |
| `RUST_LOG` | `info` | how much is logged |

Certificates of an internal CA: set `SSL_CERT_FILE` to a PEM file that holds
them. idp then trusts this file alone, so it holds the public ones too, or
Google and the mail server are refused.

With `deploy/compose.yml`, `.env` fills in only what [`env.example`](../deploy/env.example) names. All others go into a file beside it,
`compose.override.yml`. Compose reads it by itself, or, if `COMPOSE_FILE` is set, once it is named there too:

```yaml
services:
  idp:
    environment:
      SSL_CERT_FILE: /certs/all.pem
    volumes:
      - ./certs:/certs:ro
```

There is no public address to set: each tenant has its host, and that is all
that decides which one a request is for. An unknown host gets 404.

## Two instances

Only for a [second instance](deployment.md#a-second-instance); `compose.second.yml` sets them.

| Variable | Default | Meaning |
|---|---|---|
| `IDP_INSTANCE` | empty | `1` or `2`: which of the two this is. Empty: there is one, and nothing below counts |
| `IDP_OTHER` | required with it | address of the other one, e.g. `192.0.2.12:8862` |
| `IDP_OTHER_CERT_FILE` | required with it | its certificate. Nobody else is spoken to |
| `IDP_INSTANCE_KEY_FILE` | required with it | the own key and certificate, from `idp instance new-key` |
| `IDP_PEER_ADDR` | `:8862` | where the other one and the commands reach this one |
| `IDP_WITNESS`, `IDP_WITNESS_CERT_FILE` | empty | address and certificate of the [witness](deployment.md#the-witness). Empty: a person decides |

`idp witness` reads `IDP_INSTANCE_KEY_FILE` and `IDP_PEER_ADDR` as well, and

| Variable | Default | Meaning |
|---|---|---|
| `IDP_FIRST_CERT_FILE`, `IDP_SECOND_CERT_FILE` | required | the certificates of instance 1 and 2 |
| `IDP_WITNESS_FILE` | required | where it keeps its line. If the file is lost, nobody takes over until the one that writes has reported |

## An outpost

`idp outpost` guards apps without a login ([outposts](outposts.md)). It needs no database and none of the settings above.

| Variable | Default | Meaning |
|---|---|---|
| `IDP_OUTPOST_FILE` | required | where it keeps its key, its hosts and its sessions. The folder has to be there, for it alone. It is replaced as a whole, so the folder must be writable, too |
| `IDP_OUTPOST_LINE`, `IDP_OUTPOST_LINE_FILE` | empty | the line that joins it, or a file with it. It works once; afterwards nothing needs it any more |
| `IDP_OUTPOST_ADDR` | `127.0.0.1:8870` | where the reverse proxy asks. Nobody else should reach it |

## Internal address

Under `IDP_INTERNAL_ADDR` idp answers to the internal names of its tenants
(`--internal-host`, with the port, as services call it: `idp.internal:8861`),
with TLS 1.3 and a certificate of a CA of its own. It serves only what programs ask
for themselves: discovery, keys, tokens, rights, and the way to
[connect themselves](pairing.md); no pages and no sign-in.

- `idp backchannel ca` prints the certificate of the CA. A service gets it by hand,
  or by itself with the line of `idp client pair`, which holds its fingerprint. It
  trusts **no other** there; the system's list does not know it.
- idp makes the certificates itself, for 90 days, and new ones in time.
- Nothing may stand before this address, no reverse proxy either. A proxy could
  not show the right certificate, and that is the point ([threat model](threat-model.md), T30).
- At the public address idp does not answer to the internal names.

## Database user

idp needs a user of its own without `SUPERUSER` and without `BYPASSRLS`, and it
must own the database. Otherwise nothing in the database would keep tenants
apart, so it refuses to start.
[`docker/initdb/01-databases.sql`](../docker/initdb/01-databases.sql) shows how.

## Sealing key

Password hashes and private keys, later also seeds, are sealed with a key that
is not in the database ([threat model](threat-model.md), T29).
`idp seal new-key` prints a line for the file:

```text
# <id> <key in base64>; the first line seals, all of them open
```

- **Without the file the database is worthless.** Keep a copy where the
  backups are not.
- At the first start idp puts a proof into the database. With another key it
  refuses to start.
- Only idp's user may read the file.

## Commands

The commands work on the machine, also while the service is down; with two instances only where idp writes and runs. `--host` is
the public host of a tenant. What they do is in the audit log, as "command".

| Command | Does |
|---|---|
| `idp serve` | brings the database up to date and serves |
| `idp migrate` | only brings the database up to date |
| `idp seal new-key` | prints a new line for the sealing key file |
| `idp backchannel ca` | prints the certificate of the CA of the [internal address](#internal-address) |
| `idp backup new-key` | prints a pair of keys for the backups |
| `idp backup now` | writes a backup, besides those of every night. With `--of-old-data` also where idp does not write any more |
| `idp restore --from F --journal D --key K`, `idp restore --open` | brings a backup back into an empty database; opens sign-in after that ([steps](operations.md#backup-and-restore)) |
| `idp seal rotate` | seals everything with the first key of the file ([steps](operations.md#keys)) |
| `idp keys rotate --host H --now` | replaces the signing keys at once |
| `idp emergency sign-in --host H --email E` | prints a link that signs an administrator in, once, for 15 minutes ([emergency](operations.md#emergency)) |
| `idp emergency end-sessions --host H --all` | signs everybody out |
| `idp tenant create --host H --name N [--internal-host I] [--gather-minutes M]` | adds a tenant; M is how long [mails about changes](mail.md#several-changes-one-mail) wait, 3 to begin with |
| `idp account create --host H --email E --name N [--admin]` | adds an account and prints the first password, once |
| `idp account suspend`, `resume` `--host H --email E` | closes an account and ends its sessions; opens it again |
| `idp account unlock-password --host H --email E` | lets a password count again that rests after 100 wrong ones |
| `idp account start-over` `--host H --email E` | for somebody who lost everything: takes away passkeys, app, codes and sessions and prints a new password |
| `idp account give-admin`, `take-admin` `--host H --email E` | gives or takes the right to administer; it rests until the account has a passkey or an app |
| `idp client …` | programs people sign in to: [programs](programs.md) |
| `idp client pair --host H [--name N] [--at HOST] [--for 15m\|1h\|1d\|7d] [--anew ID]` | prints one line, with which a program [connects itself](pairing.md): once, and only at that host if one is named. With `--anew` the program gets a new key, and what it had before ends |
| `idp instance status [--short]` | which of two instances writes, and what is wrong |
| `idp instance hand-over` | the other one writes from now on; where it writes now |
| `idp instance take-over --the-other-is-off [--yes]` | this one writes, because the other one is gone |
| `idp instance alone` | this one, which wrote last, goes on without the other |
| `idp instance single` | there is one instance again |
| `idp instance new-key`, `certificate` | prints a key with its certificate; prints the certificate of this one |
| `idp witness` | runs the witness of two instances |
| `idp outpost` | runs an [outpost](#an-outpost) |
| `idp audit check --host H` | computes the seals of the audit log again |
| `idp healthcheck` | asks `/readyz`, or an outpost for `/healthz`; for the container |

`/healthz` answers as long as the process runs, `/readyz` only with a working
database.

The first start of a deployment, step by step: [deployment](deployment.md).
