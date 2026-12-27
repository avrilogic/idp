# Review as an attacker

On 2026-12-24 an independent AI agent read these documents and the specs with one task: break it. It
got the documents, not our reasons. This page says what became of each finding, so that nobody
has to find it again. The second round, with the code of phase 1, is [below](#second-round-the-code-of-phase-1).

## Taken over

| | Finding | Now |
|---|---|---|
| 1 | Whoever may change the reverse proxy, or holds a certificate for idp's name, can send idp's traffic elsewhere and show a false page | nothing that passes the proxy is trusted for more than a browser: programs ask at the internal address, where idp ends TLS itself with a CA of its own ([operations](operations.md#where-it-runs)). What remains is a false page under the right name ([threat model](threat-model.md#running-it), T30) |
| 2 | A compromised service that sees password **and** app code can sign in at idp itself | no code is ever typed in a service; typing passwords only for plain accounts ([services](services.md#e-mail-and-password-typed-in-the-service)) |
| 3 | A restore revives ended sessions, old passwords, stolen keys | journal every minute, five steps, all sessions and signing keys new ([operations](operations.md#backup-and-restore)) |
| 4 | The comparison repaired sessions, not suspended accounts | it covers accounts, too ([after a gap](confirmed-sign-in.md#after-a-gap)) |
| 5, 18, 20 | A stolen key can swallow events; a comparison can end sign-ins under way; events can arrive in the wrong order | events are numbered without gaps, applied in order, compared as of a number ([the stream](confirmed-sign-in.md#the-stream)) |
| 6, 25 | "Separate" let a thief leave idp's reach; the kept old hash was the central password's | fresh sign-in at idp, new local password, no old hash ([undoing it](services.md#undoing-it)) |
| 7 | One person's odd data could stop a service for all | such events are passed over; copied addresses are not unique |
| 8 | Whoever may write to the registry, any CI job for example, could replace idp's image | signed digest, rollout by hand ([operations](operations.md#where-it-runs)). And no CI on idp's machine: a job that reaches the Docker daemon there is root there |
| 9, 10 | Recovery: the mailbox could become the second factor; a recovery code led nowhere | [Recovery](accounts.md#recovery) |
| 11, 21 | App codes could be guessed without end; strangers could lock people out | one count for passwords and codes, known browsers count for themselves ([guessing](accounts.md#ways-to-sign-in)) |
| 12 | `epoch` was only in the policy bundle, and could collide | a time, in every answer to a service |
| 13 | The internal address had no tenant, and a default that silently removed the second way | second name per tenant, no default |
| 14, 15, 16 | Leaving a group ended no session; idp did not know who is admin in a service; an agent in a signed-in browser could give rights | [accounts](accounts.md) |
| 17 | `pg_dump` does not work with forced row level security; old sealing keys were needed and not kept | first a user of its own for the backup, now idp's own user, tenant by tenant; keys kept 12 months |
| 19 | Signing in again as somebody else could lift a stolen session | the attempt names the expected account |
| 22 | A permanent local admin in every service is the weakest door | made on demand, ends by itself |
| 23, 24, 26 | `POST` at the authorization endpoint, more ways to gain rights by a manifest, contradictions | corrected where they stood |

Four questions had no answer and have one now: a password alone does not open an account with a passkey;
API keys obey the time limits; a service never says which id an account has; what a service
says about a Google account is a hint.

## Not taken over

| Advice | Why not |
|---|---|
| Drop typing the central password in services, and taking over hashes | Jean asked for both. It is kept small, and he decided with the price in view ([D3](design.md#decisions-that-are-jeans)). Without it half of phase 3 would go, and the largest remaining threat of a service (T18) |
| Drop the announcement, keep the stream for ending sessions only | Jean asked for it. The review is right that it is a second look rather than a second lock, and the [page](confirmed-sign-in.md#what-the-second-leg-really-adds) says so. It stays because no session begins unless the channel that can end it works |
| Roles only, Cedar later | followed halfway: conditions are built when the first real one turns up. Roles are evaluated by Cedar from the start, because two evaluators one after the other are more work than one. **Since 2026-12-25 the plan is the advice**, without Cedar in what runs: [why](permissions-research.md#cedar-weighed-again) |

## Tried by the review and held

Redeeming a code while the account is being suspended; phishing a code with a stolen service key; other
subdomains against cookies and passkeys; passing off an event as an ID token; a program that links by user name, as
long as only admins set names; registering somebody's address before them.

## Second round: the code of phase 1

On 2026-12-24, by another AI agent that did not write it, by reading only. No way in for a stranger without a password, session or
mailbox. Seven findings, all repaired the same day:

| | Finding | Now |
|---|---|---|
| 1 | Somebody who was in an account for a while could leave two addresses there; one of them opened it again after its owner had come back | coming back drops every younger address; a reset and `start-over` keep the one address that is named ([recovery](accounts.md#recovery)) |
| 2 | Other links to come back stayed good after a recovery or a new password | they go with the sessions |
| 3 | Files with odd names on idp's machine made the fetching machines delete old backups | only names of the exact form are fetched, the time that counts is when they came, monthly copies lie apart |
| 4 | A restore brought back a removed address, and spent recovery codes, without saying so | codes go; what cannot be taken away again is listed as *STILL THERE* |
| 5 | A suspended or removed administrator got the right back when let in again, without a touch | the right goes with suspending and leaving |
| 6 | A stranger who asked for links kept an invited person from joining | mails are counted by purpose |
| 7 | "Wait" told that two addresses are one person | counted by what was typed |

Two hints for whoever installs it: the user that fetches backups must not have the same number as the owner of the sealing key
(`setup.sh` takes a group of its own); and the reverse proxy must pass on the address of the real client, or the whole internet
counts as one ([configuration](configuration.md), `IDP_TRUST_PROXY`).
