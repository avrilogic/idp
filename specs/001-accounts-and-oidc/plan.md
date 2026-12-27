# Implementation Plan: Accounts and OpenID Connect

**Branch**: `001-accounts-and-oidc` | **Date**: 2026-12-24 | **Spec**: [spec.md](spec.md)

Jean decided D1 to D4 on 2026-12-24 and said the same day that building starts. Built in 1.0.0.

## Summary

The template's `account` module is replaced by three modules: `tenant`, `account` (people, factors, signing in,
sessions) and `provider` (programs, codes, tokens). `audit` and `seal` serve all of them. The standard's endpoints are thin HTTP adapters over the same use cases as the Connect API.

## Technical Context

**Language**: Rust 1.99+, edition 2024; SvelteKit 3 as in the template

**New dependencies** (each looked up again when it is added; state 2026-12-24 in
[sources](../../docu/sources.md#libraries-newest-versions-on-2026-12-24)):

| Crate | Where | Why not by hand |
|---|---|---|
| `webauthn-rs` | server, adapter `passkey` | the protocol has many traps; without OpenSSL since 0.6 |
| `jsonwebtoken` with `aws-lc-rs` | server, adapter `sign` | signatures; the same crypto library the template uses for TLS |
| `reqwest` | server, adapter `upstream` | HTTP; `openidconnect` was planned and not taken ([versions](../../docu/versions.md)) |
| `totp-rs` | server, adapter `codes` | RFC 6238 |
| `aws-lc-rs` directly | server, adapter `seal` | AES-256-GCM; is in the tree already |
| `age` | server, `backup` | encryption to a public key |
| `rcgen` | server, adapter `backchannel` | certificates for the internal address; served by `rustls`, which is in the tree already |

The core gets **no** new dependency. What needs a library is a port: `Passkeys`, `Signer`, `Upstreams`, `Codes`,
`Secrets`. Sealing is no port: the stores do it on the way into the database.

**Storage**: PostgreSQL 19, [data-model.md](data-model.md)

**Testing**: aggregates as tables; stores against PostgreSQL; stories through the contract; browser tests with a
virtual authenticator for passkeys only; the conformance suite in Docker, by hand before a release and not in CI

**Performance**: SC-005 · **Scale**: dozens of people, tens of programs

## Constitution Check

| Principle | Result |
|---|---|
| I simple | one binary, one database. Seven new dependencies, reasons above. The seldom used `outpost` role is not in this phase |
| II core | rules in the aggregates `Account`, `Attempt`, `Client`, `ServiceSession`; libraries behind ports; an attempt has states of its own, so nothing hangs in an open transaction while Google or the mail server answers |
| III contract | Connect for the web app, standard endpoints listed in [contracts/http.md](contracts/http.md) (allowed since 1.1.0) |
| IV trust | upstream hosts and logout addresses only from allowed lists, no redirects followed, 5 s limit |
| V real tests | a test program and a test Google run as real HTTP servers in the test process |
| VI versions | looked up when added |
| VII closed | FR-002, FR-003, FR-061, FR-070, FR-071, FR-073 |

## Structure

```text
backend/crates/core/src/
├── tenant/      # Tenant; the list by host
├── account/     # Account (aggregate): states, addresses, factors, recovery; Group; Invitation;
│                # Attempt: the steps and what is still missing; Session; limits
├── provider/    # Client, Request, ServiceSession (aggregates), Code, claims
└── keys/        # which key is next, active, old: rule and clock, no cryptography
backend/crates/server/src/
├── tenant/ account/ provider/ audit/   # pg.rs, rpc.rs, http.rs each
├── access.rs letters.rs                # who may call what; every mail idp writes
├── passkey.rs upstream.rs codes.rs sign.rs seal.rs   # adapters of the ports
├── backup.rs emergency.rs                      # commands
└── db.rs        # transaction helper that sets the tenant; refuses to start on BYPASSRLS
webui/src/routes/
├── (signin)/    # sign-in, code, recovery, invitation: no app frame, strict CSP
├── account/     # me: profile, factors, devices, my log
└── admin/       # people, groups, programs, settings, log, health
```

## Order of work

Each step ends with something that runs and its tests. A story is done with its API tests.

1. **Ground**: tenants, transaction helper with row level security, sealing, audit. `notice` and the old
   `account` go. Proves FR-001 to 004, 070, 071, 073.
2. **Password sign-in** of the first account from the command line, attempts, sessions, limits. FR-014, 030 to 033, 060 to 062.
3. **OpenID provider**: keys, client by command line, code flow, claims. *First use: one program in development.* FR-040 to 048, 072.
   First run of the conformance suite here, not at the end.
4. **Factors**: passkey, app, recovery codes, step-up, one touch per act. FR-015 to 018, 021, 022, 036.
5. **People and programs**: invitations, mail, recovery, groups, the admin pages. FR-010 to 013, 019, 020.
6. **Google**. FR-034, 035.
7. **Devices, back-channel logout, mails on new sign-ins**. FR-037, 049, 050.
8. **Operation**: emergency commands, backup, journal, restore drill, internal address, signed image, health,
   `docu/deployment.md`. FR-074 to 078.
9. Conformance suite, threat list with its tests (SC-006), a security review of the whole phase, then the
   deployment on Jean's word.

## Decided on the way, with reasons

| Question | Decision | Because |
|---|---|---|
| Refuse other tenants by code or by the database? | both | the first gives good errors, the second catches the forgotten `WHERE`; two lines in the transaction helper |
| Hash of the whole password with a pepper, or sealed? | sealed | works for imported hashes too, and the key can be changed without anybody signing in |
| Access tokens as JWT? | no, random | only idp reads them; revoking is deleting |
| Consent page for programs? | no | all programs belong to the tenant and are registered by an admin. The first program of a stranger needs one: phase 6 |
| Audit chained entry by entry? | sealed each minute by a job | otherwise every sign-in waits for the one before |
| Limits in memory as in the template? | in the database | a restart must not give a guesser a new start |
| Internal address through the proxy, with the LAN's CA? | no, idp ends TLS there itself, own CA for one name | whoever can change the proxy's hosts could take idp's place on both ways at once |
| A module `signin` of its own? | no, part of `account` | both need the same passwords, limits and sessions, and modules do not know each other |
| Count a wrong password after checking it? | before, and taken back if it was none | otherwise a hundred at once are all under the limit |
| How do unknown and known addresses take the same time? | a decoy is hashed, and refusals leave at a multiple of 500 ms | the decoy alone left 10 ms between them under load: an account costs a few queries more |
| Download a list of leaked passwords? | no, a list of common pieces in the code | with 15 characters at least the common ones are such pieces strung together; nothing to fetch, 70 lines |
| States of a service session as in the first data model? | only offered and live; an ended one is deleted | then foreign keys end everything below in the same transaction, and no query can forget to ask for the state. The audit log remembers it |
| A table for pushed requests and one for those that wait? | one | the same life: opened by the first browser, used once |
| Does signing in again start a new session? | not in the same browser with the same account | programs hang below the session and would all be signed out by one `prompt=login` |
| Refresh tokens? | not in this phase | no program here needs one; the program has its own session |
| Step-up as a mechanism of its own? | no, signing in again in the same browser | one way that checks and counts factors. A code or a passkey is enough there; the password again would only train people to type it |
| Changing the password: the old one again? | a fresh proof (15 min) instead, as for every factor | otherwise somebody who signs in with a passkey could never replace a forgotten password |
| Tables for the app and the recovery codes? | columns of the account | there is one app and one set of codes; the version of the account then guards them too |
| Passkeys that the device does not list (not discoverable)? | no | one way to sign in, without a name; every current phone and key can do it |
| A program asks for more than the person has (`acr_values`)? | one new sign-in, then what they got | the standard calls it a wish; a loop on the sign-in page helps nobody. The program checks `acr` |
| Mails on changed factors only with the mails of step 5? | already with step 4 | without them a thief's passkey stays unseen |
| Browser test in CI? | no, by hand | the API tests do the same with a device in software; what is left is Chrome, a large download for each run |
| Administration pages of the template | gone until step 5 | administrative rights need a protected account (step 4); until then there are commands |
| Restore from the backup alone? | with the journal | a backup of last night revives what was ended today |
| A database user for the backup that may read everything? | no, idp's own user, tenant by tenant in one snapshot | one more secret that opens all of it, only for `pg_dump` |
| idp sends its backups away? | no, two machines fetch them | then idp holds no key to them, and whoever has idp cannot delete them |
| `cosign` or `minisign`? | `ssh-keygen -Y sign` | nothing to install, on Windows neither; works with a security key. `cosign` writes into a public log unless told not to |
| Does the CI build the release? | no, whoever releases it, on their own computer | a signature under what the CI built says only that the CI built it |

## Complexity Tracking

| Deviation | Why | Simpler alternative rejected because |
|---|---|---|
| Seven crates at once | see table | writing WebAuthn, JOSE or `age` ourselves breaks principle VII |
| Row level security beside the store filter | T24 is the threat with the largest damage | one net was the state of many products that leaked between tenants |
