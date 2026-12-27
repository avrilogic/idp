# Deployment

idp and its database on one Linux machine with Docker, behind a reverse proxy. All of it is in
[`deploy/`](../deploy). What the parts are for: [operations](operations.md); all settings: [configuration](configuration.md).

Commands start in the folder `/srv/idp`, as root.

## Set it up

You need: an image, a public name (`id.example.org`), a mail server with STARTTLS, and a password safe.

**The image** you build yourself, from a tag of this repository. On the machine itself is enough to begin with:

```sh
git clone --branch v1.0.0 https://code.jeanavril.com/jean/idp.git && cd idp
docker build -t idp:1.0.0 --build-arg VERSION=1.0.0 .
```

Then `IDP_IMAGE` is `idp:1.0.0`. Building it elsewhere, signing it and installing it by its digest is better, because then this machine needs
no compiler and accepts nothing that you have not signed: [a new version](#a-new-version).

**1. Folder and settings**

Copy what is in `deploy/` of the repository to `/srv/idp`; on the machine itself that is `mkdir -p /srv/idp && cp -r deploy/. /srv/idp/`. From Windows, take the whole commit, so that `.gitattributes` counts; with
`HEAD:deploy` the scripts get Windows line ends and do not start:

```sh
git archive HEAD deploy | ssh root@idp-machine 'mkdir -p /srv/idp && tar -xf - -C /srv/idp --strip-components=1'
```

Then

```sh
cp env.example .env      # and fill it in
```

**2. The backup key**, on your own computer and not on this machine: here, nobody should be able to open a backup.
Your computer needs the image for it: build it there in the same way, or fetch it with `ssh root@idp-machine docker save idp:1.0.0 | docker load`.

```sh
docker run --rm --network none idp:1.0.0 backup new-key
```

Both halves go into the password safe: the private one (`AGE-SECRET-KEY-…`) opens the backups, the public one (`age1…`, one
long line) is needed again after a restore. The public half also goes into
`/srv/idp/secrets/idp/backup.pub` (make the folder with `mkdir -p`).

**3. Secrets**

```sh
./setup.sh
```

makes the rest, sets the owners, and says what is missing. Put a copy of `secrets/idp/sealing.keys` into the password safe:
**without it, the database and every backup are worthless.** The password of the mail server goes into
`secrets/idp/smtp-password`; run `./setup.sh` again after writing a file there, it sets its owner and rights.

**4. Start it**

```sh
docker compose up -d --wait
docker compose exec idp /idp tenant create --host id.example.org --internal-host idp.internal:8861 --name "Example"
docker compose restart idp      # makes the certificate for the internal name
docker compose exec idp /idp account create --host id.example.org --email you@example.org --name "Your name" --admin
docker compose exec idp /idp backup now
ls backup
```

`account create` prints your first password, once. `--internal-host` is the name and port under which programs reach idp;
leave it out if there are none. Every other [command](configuration.md#commands) runs the same way:
`docker compose exec idp /idp …`. In a script add `-T` and `</dev/null`, or it swallows the rest of the script.

**5. The reverse proxy** sends `https://id.example.org` to port 8860, with the `Host` as it came and the address
of the client as the last entry of `X-Forwarded-For`. It ends TLS and adds nothing else. Port 8860 must be reachable for the
proxy alone: whoever gets to it directly can write any address into that header.

**6. Sign in** at `https://id.example.org`, change the password, add a passkey, keep the recovery codes. Then
*Administration → Settings → Send a test mail*, and *Administration → Health*: everything is good.

**7. Two machines that [fetch the backups](#fetching-the-backups).** Without them, the backup is lost with the machine.

**8. Try [the way back](#restore)** once, on another machine.

## Fetching the backups

On idp's machine, a user who can read the backups and nothing else (`rrsync` comes with `rsync`):

```sh
groupadd --gid 8860 idp-backup          # the group that setup.sh gives the folder to
useradd --gid idp-backup --create-home --shell /bin/sh idp-backup
# ~idp-backup/.ssh/authorized_keys, one line for each fetching machine:
command="rrsync -ro /srv/idp/backup",restrict ssh-ed25519 AAAA…
```

On each fetching machine, `deploy/fetch-backup.sh` every 5 minutes, as a user of its own:

```ini
# /etc/systemd/system/idp-backup.service, with a timer (OnCalendar=*:0/5) of the same name
[Unit]
OnFailure=<what tells you of a failed service>
[Service]
Type=oneshot
User=idp-backup
ExecStart=/usr/local/bin/fetch-backup.sh idp-backup@idp-machine:/ /srv/idp-backup
```

It fails if no backup has come for 36 hours, so it also notices that idp's machine is gone. Besides the last 30 days it keeps the
first backup of each month in `monthly/`.

## Restore

What a restore does, and what it cannot bring back: [operations](operations.md#backup-and-restore). On an empty machine, with the
folder `deploy/` in `/srv/idp`:

**1. Settings.** Fill in `.env` as before, with the same image or a newer one.

**2. Secrets** from the password safe, into files in `secrets/idp/` (`mkdir -p secrets/idp`):

| File | |
|---|---|
| `sealing.keys` | the sealing key |
| `backup.pub` | the public half of the backup key |
| `smtp-password` | the password of the mail server |

Then `./setup.sh`. If it says that it *made* a sealing key, the file was not in its place: delete `secrets` and begin this step
again. **Do not start idp yet**: it would begin a new, empty installation.

**3. The files.** Make the folder `/srv/idp/restore`, and copy the last `backup-….age` and all `journal-….age` from a fetching
machine into it. Then

```sh
chown -R 65532 restore
docker compose up -d --wait db
docker compose run --rm -v ./restore:/restore:ro idp \
  restore --from /restore/backup-2026-12-24T02-00-07Z.age --journal /restore --key -
```

It asks for the private half of the backup key: paste the line and press Enter. It can be read on the screen, so clear that
afterwards.

If it says that *the database is not empty*, idp was started before: `docker compose down`, delete the folder `db`, `./setup.sh`,
and this step again.

**4. Read the list**, and keep it. It says what was ended again since the backup, and what is lost and has to be made again. *STILL THERE*
means: something that was taken away could not be taken away again; look at that account before you open. An account
that is lost itself has no address there, only its id.

If it says that *the journal has nothing newer than this backup*, look at the fetching machines, and at idp's old one if it still
runs: is there a `journal-….age` with a later time than the backup? Then copy it into `restore`, `docker compose down`, delete the
folder `db`, `./setup.sh`, and step 3 again. If there is none, see on a fetching machine when it last came through
(`journalctl -u idp-backup`): what happened after that is missing, and before you open, look through the people for it.

**5. Start and open**

```sh
docker compose up -d --wait
docker compose exec idp /idp restore --open
```

Until then idp answers 503 to everybody, although Docker calls it healthy; a few seconds after it, no longer. Everybody has to sign in
again. When all is well, delete the folder `restore`.

**6. Send the names** `id.example.org` and the internal one to this machine. Programs notice nothing: names, client secrets and the
internal CA are the same. Then set up [the fetching](#fetching-the-backups) again.

Drills are listed [below](#drills).

## A new version

Whoever can replace the image is an administrator of idp ([why](operations.md#where-it-runs)). So a version is built and signed on the
computer of whoever releases it, and rolled out by hand.

Once: a key, with a passphrase or on a security key (`-t ed25519-sk`: then each signature needs a touch), and its public half in a file outside the
repository.

```sh
ssh-keygen -t ed25519 -f ~/.ssh/idp-release -C "idp releases"
mkdir -p ~/.config/idp
echo "release namespaces=\"idp-release\" $(cat ~/.ssh/idp-release.pub)" > ~/.config/idp/release-signers
```

Each time, after CI is green, in the checkout:

```sh
node scripts/release.mjs build registry.example.org/idp
```

builds the commit that is checked out (it must be in `origin/master`), pushes and signs it, and prints the image with its
digest. Tagged as a [version](releases.md) it is called `1.2.3`, otherwise after its commit. The signature is in `releases/`, which git ignores. Then

```sh
node scripts/release.mjs roll-out registry.example.org/idp@sha256:… -- \
  ssh root@idp-machine /srv/idp/update.sh {image}
```

checks the signature and only then runs the command after `--`, with the image in place of `{image}`. `update.sh` writes it into `.env` and
starts it. The way back is the same command with the image before.

Built on the machine itself, there is nothing to sign: build the new tag, name it in `.env` (`IDP_IMAGE=idp:1.0.1`), `docker compose up -d --wait`.

idp brings the database up to date at its start and writes a backup before that. The version before still runs on the new tables, so
going back one version needs no restore. Two or more need one.

**With two instances** the machine of the copy goes first, and people wait for some seconds only:

1. `update.sh` on the machine that follows. It brings no tables up to date, since it does not write.
2. `docker compose exec idp /idp instance hand-over` on the one that writes. The other one brings the tables up to date and opens.
3. `./follow.sh` here, still with the version before. It works on the new tables, so if the new one misbehaves: hand over back.
4. `update.sh` here, once the new version has proved itself.

With an image that you have built on each machine, name its tag in `.env` and `docker compose up -d --wait` wherever `update.sh` stands here.

Do not update the
one that writes directly: if it is away for more than 20 seconds, the other one takes its place.

## A second instance

Two machines with idp and a database each. One writes and answers, the other one has every change before it counts, and takes over: by
command in seconds, and with a [witness](#the-witness) by itself in about half a minute. What it can do and what not:
[instances](instances.md). It replaces no backup.

You need: a second machine that you trust as much as the first (it has the same secrets), on another host; both reach each other on the ports
5432 and 8862, and nobody else should. *Machine 1* is the one that runs now.

**1. Settings and secrets**, on machine 1. Everything in `deploy/` of this version, then the whole folder without the data to machine 2:

```sh
cd /srv/idp && tar -cf - --exclude=./db --exclude=./backup . | ssh root@machine-2 'mkdir -p /srv/idp && tar -xpf - -C /srv/idp'
```

Then in `.env` on both ([what they mean](configuration.md#two-instances)); addresses, no names:

```sh
COMPOSE_FILE=compose.yml:compose.second.yml
IDP_INSTANCE=1
IDP_OTHER_HOST=192.0.2.12
IDP_LISTEN_PEER=192.0.2.11
```

That is machine 1 with the address 192.0.2.11. On machine 2 the instance is 2, and the two addresses change places.

If there is a `compose.override.yml`, name it in `COMPOSE_FILE` as well: it is not read by itself any more. On machine 2 also `./setup.sh`.

**2. Exchange the certificates.** On both:

```sh
./second.sh
```

It makes a key, prints its certificate and stops. Put each certificate into `secrets/idp/other.pem` on the *other* machine, and run it again on both.
The keys stay where they were made.

**3. Begin.** On machine 1; people wait for some seconds:

```sh
./first.sh
```

On machine 2, which copies the whole database:

```sh
./follow.sh
```

At its end it says that one writes and the other one follows. *Administration → Health* shows both.

**4. Try it** at once, and then there and back:

```sh
docker compose exec idp /idp instance hand-over     # where it writes
./follow.sh                                         # here again, afterwards
```

**5. The ways to it.** The reverse proxy gets both machines as targets, port 8860; the internal name gets both addresses. The one that does not
write refuses the connection, so whoever asks goes on to the other one. Two things to know:

- A program or proxy **on the same machine** as an idp that is closed does not see a refusal: Docker takes the connection and drops it. It needs a proxy that tries the next one after such an error, too, or the
  address of the other machine first.
- nginx: `proxy_connect_timeout 1s; proxy_next_upstream error timeout;`, or a dead machine costs a minute.

**6. The backups.** Both write them, each while it is the one that writes. [Fetch](#fetching-the-backups) them from both.

### The witness

Without it a person decides when a machine is gone. With it the copy takes over by itself. It stands at a third place, which does not fail together with
one of the two, and knows one line: which one writes. It has no data and no key of idp.

There, `witness.yml` in a folder of its own, with an `.env` of two lines (`IDP_IMAGE`, `IDP_WITNESS_LISTEN`: the address that the two reach):

```sh
mkdir -p secrets witness && chmod 700 secrets witness
docker run --rm --network none <image> instance new-key > secrets/instance.pem
# the certificates that second.sh printed: secrets/first.pem and secrets/second.pem
chown -R 65532:65532 secrets witness
docker compose -f witness.yml up -d --wait
```

On both machines: its certificate (the lower part of its `instance.pem`) into `secrets/idp/witness.pem`, `IDP_WITNESS=<address>:8862` into `.env`, `./second.sh`, and
`docker compose up -d`, the one that follows first. `idp instance status` then says what the witness knows.

### When a machine is gone

| | |
|---|---|
| With a witness | nothing to do. A mail says that the other one writes. When the machine is back, it answers nobody; `./follow.sh` there |
| Without | on the other machine: `docker compose exec idp /idp instance take-over --the-other-is-off`. **Only if it is really off**, and it must stay off until you can run `./follow.sh` there |
| The one that followed is gone | idp goes on alone after 5 seconds, and says so by mail. When it is back in time, it follows by itself, else `./follow.sh` |
| `./follow.sh` says that the database does not start | look at `docker compose logs db`; if nothing of it is needed, `./follow.sh --discard` |
| Neither the other one nor the witness answers | idp closes, or does not open: it cannot know who writes. If the other one is really off: `idp instance alone`, or `take-over` at the copy |
| `idp instance status` says *an old state of the machine* | a snapshot of the machine that writes was started, and the other one has more. With a witness that one takes over by itself. Without: `docker compose down` here, `take-over --the-other-is-off` there, then `./follow.sh` here |
| Both are gone | start them. If one is lost for good, the other one as above. If both are: [restore](#restore) |

What was changed on a machine and nowhere else is in an encrypted backup of `follow.sh`, in `backup/old`.

**Back to one.** Switch the other machine off. Where it writes:

```sh
docker compose exec idp /idp instance single
docker compose exec db psql -U postgres -d idp -c 'SELECT pg_drop_replication_slot(slot_name) FROM pg_replication_slots'
```

The second line matters: PostgreSQL would keep every change for the copy that does not come any more, until the disk is full. Then take the lines out of
`.env` and `docker compose up -d`.

## An outpost

For apps without a login of their own, on the machine of the reverse proxy: [`deploy/outpost.yml`](../deploy/outpost.yml), step by step in
[outposts](outposts.md#setting-one-up). It runs the same image as idp and is brought up to date the same way, after idp itself. Its file needs no backup: if it is lost, a new line
joins it again, and people sign in once more.

## Drills

A restore is tried twice a year, and the hour without idp ([list](operations.md#nothing-that-repairs-idp-may-need-idp)) once.

| Date | What | Took | Found |
|---|---|---|---|
| 2026-12-24 | Restore on an empty machine (a container with its own Docker), by a helper who had only this page; everything typed by script | 1 min for steps 1 to 5 | the database did not start: the owner of its folder. Fixed, with seven unclear places in this guide |
| 2026-12-26 | A second instance and a witness, on three empty machines (containers with their own Docker), typed by script from this page | 1 min for the steps 1 to 4 | the copy could not be put into its place (the image keeps a folder to root), and a script waited for a health that comes later. Both fixed |
| 2026-12-26 | The same: the machine that writes loses its power, under load, with nginx in front | 27 s until the other one wrote; nothing that was confirmed was lost | it came back and answered nobody, as it should |
| 2026-12-26 | Restore from a second copy, on another machine: in memory, in a network without a way out, no mail server; typed by script | 1.5 min for steps 1 to 5, the images were there already | nothing was missing: every entry of the log, people, passkeys, programs, and the same internal CA. Two finds: the restore said *WITHOUT a journal* also when the journal was there and had nothing newer than the backup (fixed); and if idp's image comes from a registry, keep a copy of it at a place that does not fail together with idp's machine. |
