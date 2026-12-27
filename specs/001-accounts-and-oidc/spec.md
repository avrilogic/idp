# Feature Specification: Accounts and OpenID Connect

**Feature Branch**: `001-accounts-and-oidc`

**Created**: 2026-12-24

**Status**: Decided 2026-12-24 ([D1 to D4](../../docu/design.md#decisions-that-are-jeans)), built in 1.0.0

**Input**: "First of all manage accounts; have signing in with Google and so on go through it, one central place;
several tenants, but one for everything to begin with"

Background: [accounts](../../docu/accounts.md), [threat model](../../docu/threat-model.md),
[operations](../../docu/operations.md). `T…` names a threat there.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One account for finished software (Priority: P1)

Jean opens Gitea, clicks "Sign in with id.example.org", signs in once with e-mail and
password, and is in. In Nextcloud, opened afterwards, one click is enough.

**Why this priority**: it is the whole use of the phase, and needs no change in any program.

**Independent Test**: a fresh idp, one account, one client; the conformance suite plays the program.

**Acceptance Scenarios**:

1. **Given** a registered client and an account, **When** the person signs in at the program,
   **Then** the program gets an ID token with this account's `sub`, confirmed address, name and groups.
2. **Given** a live session at idp, **When** a second program asks, **Then** no password is asked.
3. **Given** a live session, **When** the program asks with `prompt=login` or a `max_age` that has passed,
   **Then** the person signs in again.
4. **Given** a client that only assigned people may use, **When** somebody else signs in, **Then** idp says so on
   its own page and the program gets `access_denied`, no code.
5. **Given** a redirect address that differs in one character, **When** the browser arrives,
   **Then** idp shows an error page and redirects nowhere.

### User Story 2 - An account that is hard to steal (Priority: P1)

Jean adds a passkey on the PC and one on the phone, an authenticator app, and writes down the
recovery codes. From then on, signing in is a touch.

**Why this priority**: from this phase on, the account opens several programs. A password alone is too little.

**Independent Test**: with a virtual authenticator in the browser and a TOTP generator in the test.

**Acceptance Scenarios**:

1. **Given** an account with a passkey, **When** the person chooses it, **Then** they are signed in
   without a password, with `acr=phr`.
2. **Given** a password and an authenticator app, **When** the password is right, **Then** a code is asked;
   the same code does not work twice.
3. **Given** a lost phone, **When** the person uses the password and a recovery code, **Then** they are in,
   the code is spent, a mail says so, and for 15 min they can remove the lost passkey and add a new one.
4. **Given** one passkey and no password, **When** the person removes the passkey, **Then** it is refused, since
   it is the last way in.
5. **Given** a session older than 15 min, **When** the person changes a factor, **Then** they sign in again first.
6. **Given** the role tenant admin and only a password, **When** the person opens Administration, **Then** they
   are asked to add an app or passkey and see nothing else there.
7. **Given** an account with a password and a passkey but no app, **When** somebody signs in with the password alone,
   **Then** they are asked for the passkey or a recovery code and get no further (T12).
8. **Given** an admin signed in a minute ago, **When** a program in the same browser calls "make Bob an admin", **Then** nothing
   happens without a touch of the passkey for this one act (T32).

### User Story 3 - Letting people and programs in (Priority: P1)

As tenant admin, Jean invites Ada, registers Nextcloud, and allows only the group "family" to use it.

**Independent Test**: through the contract, with Mailpit as mailbox.

**Acceptance Scenarios**:

1. **Given** an invitation for an address, **When** Ada opens it, types the code sent by mail and chooses a
   password, **Then** her account is active and the address confirmed.
2. **Given** a new client, **When** it is saved, **Then** the page shows issuer, client id, the secret once, and
   what to enter in the program.
3. **Given** Ada is suspended, **When** this is saved, **Then** her sessions end, programs with back-channel logout are told,
   and she cannot sign in.
4. **Given** two admins edit the same client, **When** the second saves, **Then** "changed in the meantime", nothing lost.

### User Story 4 - When things go wrong (Priority: P1)

Jean has lost all factors, or the machine has burnt down.

**Why this priority**: without it, nothing important may depend on idp.

**Independent Test**: restore on an empty machine from backup and sealing key.

**Acceptance Scenarios**:

1. **Given** access to the machine, **When** Jean runs `idp emergency sign-in`, **Then** a link for 15 min is printed,
   it works once, all admins get a mail, the audit log has an entry. Jean can change his factors with it; Administration opens after
   he has used the new one.
2. **Given** last night's backup and the sealing key, **When** they are restored on an empty machine, **Then** within
   30 min people sign in with the same factors, and no code, session or signing key from before works.
3. **Given** the public signing key of yesterday, **When** `keys rotate --now` ran, **Then** a token signed with the old
   key is refused by a program that has fetched the key set again.
4. **Given** a backup of Monday, and on Tuesday Bob suspended, Ada's passkey removed and Eve's password changed, **When** Monday is
   restored on Wednesday, **Then** Bob is suspended, the passkey is gone, Eve's old password does not count, and nobody can sign in
   before an admin has seen this list (T36).

### User Story 5 - Who is signed in where (Priority: P2)

Ada sees her devices and the programs below each, and ends the session on the tablet she gave away.

**Acceptance Scenarios**:

1. **Given** two browsers and three programs, **When** Ada opens Devices, **Then** she sees both with the
   programs below, last use and rough place (the address as such, no lookup elsewhere).
2. **Given** she ends one, **When** that browser comes back to idp, **Then** it has to sign in.
3. **Given** she chooses "everywhere", **Then** only the current session is left.
4. **Given** a sign-in from a browser never seen, **Then** she gets a mail with time, browser and a link to Devices.

### User Story 6 - Google (Priority: P2)

Ada links her Google account and uses it instead of the password.

**Acceptance Scenarios**:

1. **Given** a linked Google account, **When** she signs in with it, **Then** she is in; if her account has a passkey or an app,
   that or a recovery code is asked for.
2. **Given** a Google account with Ada's address that is not linked, **When** somebody signs in with it, **Then** nobody gets into Ada's
   account. The page says: sign in and link it.
3. **Given** an invitation, **When** a newcomer accepts it with Google, **Then** the account is made; if Google does not
   speak for the address, a code by mail confirms it first.
4. **Given** an admin, **When** they sign in with Google alone, **Then** Administration stays closed until the second factor.

### User Story 7 - What happened (Priority: P3)

Jean looks up who changed the redirect address of Nextcloud last week.

**Acceptance Scenarios**:

1. **Given** a change, **Then** the log shows who, when, from where, before and after; a secret shows as "changed".
2. **Given** an ordinary person, **Then** they see their own entries only.

### Edge Cases

- **Mail is down**: signing in works. Inviting and recovery say that no mail could be sent; nothing is half done.
- **Clock of the phone is wrong**: codes one step before and after count; the page names the clock as a possible reason.
- **The same address twice**: once per tenant. Whoever confirms later is told that it belongs to an account;
  whoever only typed it learns nothing.
- **Somebody registers a foreign address and waits**: without the code from the mail nothing comes of it (T9).
- **Browser goes back, two tabs, attempt expired**: the page starts the same request again, without losing where the
  person wanted to go; after 15 min it says so.
- **Cookies blocked**: said plainly, instead of a loop.
- **A program sends rubbish** (unknown client, unknown address): error page of idp, never a redirect.
- **The host name is unknown**: 404, no default tenant.
- **Google is down**: the button says so; the other ways stay.
- **Restart in the middle of a sign-in**: attempts are in the database and go on.
- **Eighty sign-ins at once**: four hashes run, others wait up to 5 s, then "try again in a moment". Memory stays below 400 MB,
  even with imported hashes of 64 MiB (phase 3).

## Requirements *(mandatory)*

### Tenants (T24)

| | Requirement | Accepted when |
|---|---|---|
| FR-001 | The host name alone chooses the tenant, by its public or its internal name; an unknown one gets 404. The internal name serves only what programs ask for, no pages and no sign-in | request with a foreign `Host`: 404, nothing about other tenants; `/oauth/authorize` under the internal name: 404 |
| FR-002 | Every table with tenant data has the tenant in its primary and foreign keys and forced row level security; a query without a tenant fails | a test lists all tables from the catalogue and fails for one without; a query without tenant fails |
| FR-003 | Every store method refuses another tenant's id as "not found" | a test with two tenants calls each |
| FR-004 | One tenant is made by the command line. There is no page for tenants yet | `idp tenant create --host … --name …` |

### Accounts and factors

| | Requirement | Accepted when |
|---|---|---|
| FR-010 | States and changes as in [accounts](../../docu/accounts.md#accounts); a rule is a method of the aggregate | table test: every action in every state |
| FR-011 | An account comes from an invitation, the command line, or open sign-up if the tenant allows it. It begins with a confirmed address; an invitation is not an account | US3.1; open sign-up is off by default |
| FR-012 | An address is unique in the tenant and belongs to an account only after its code was typed in. Before, there is nothing that could hold a password, passkey, session or link (T9) | the password, the provider and the session come with or after the code; two who ask for the same address: whoever types their code first has it, the other is told so |
| FR-013 | Usernames are optional, unique, set by admins only, never reused | setting one as an ordinary person is refused; the name of a purged account cannot be given again |
| FR-014 | Passwords: 15 to 200 characters; without common pieces, address and name at least 8 characters, 5 of them different, must remain; argon2id 19 MiB, 2 passes, sealed | limits on both sides; the database shows no `$argon2id$` |
| FR-015 | Passkeys with user verification, several, with names; relying party id is the host | sign-in without a user name; an answer from another origin is refused |
| FR-016 | Authenticator app with one step of tolerance; a code counts once | US2.2 |
| FR-017 | Ten recovery codes, shown once; new ones replace all old ones | US2.3; the database holds hashes |
| FR-018 | The last way to sign in cannot be removed. Changing factors, addresses or recovery needs a sign-in no older than 15 min with the strongest factor the account has. A recovery code or the emergency link counts as that, for changing one's own factors only | US2.3, US2.4, US2.5, US4.1 |
| FR-019 | Recovery as in [accounts](../../docu/accounts.md#recovery); links open a page with a button and work once | one test per row; a protected account is not opened by mail alone, nor by mail and password, nor by mail and Google; an admin account is not opened by mail at all (T16) |
| FR-020 | Every change of factors, addresses and every recovery sends mail to all confirmed addresses | read from Mailpit |
| FR-021 | Plain and protected accounts as in [accounts](../../docu/accounts.md#ways-to-sign-in): with a passkey or app, password or provider alone never signs in. The first of them shows the recovery codes | US2.7; table test over all sets of factors |
| FR-022 | Giving administrative rights, resetting factors of others, adding or changing keys, programs and redirect addresses need a passkey or a new code for this one act, bound to the act on the server (T32) | US2.8; the answer for one act does not work for another |

### Signing in (T10 to T15)

| | Requirement | Accepted when |
|---|---|---|
| FR-030 | An attempt lives on the server, bound to a cookie of this browser, for 15 min. Steps cannot be skipped by calling a later one | calling "finish" before the second factor is refused |
| FR-031 | Unknown address, wrong password and resting password: same answer, the owner of a resting one gets a mail; same time within 10 % in the median over 50 calls | test measures it |
| FR-032 | Limits for wrong passwords and codes together: 10 per account and address in 15 min; 100 per client address (IPv6: /64) in an hour over all accounts; after 100 in a row for an account password and codes rest. Only a complete sign-in sets the count back. A browser that signed in to the account before has a count of its own | counts survive a restart; a passkey works while the password rests (T11); right password and wrong codes in turn: rests after 100; 100 failures from elsewhere, and the known browser still gets in |
| FR-033 | At most four hashes run at once, waiting at most 5 s (T28) | 80 sign-ins at once: no failure of others, memory below 400 MB |
| FR-034 | Google and other OpenID providers: linked by issuer and subject. State, nonce, PKCE, signature, issuer, audience and time are checked | US6; an ID token with another `aud`, expired, or with another `nonce` is refused, against a real test issuer |
| FR-035 | An address from a provider counts as confirmed only when the provider speaks for it. For Google: `@gmail.com`, or `email_verified` with `hd` | `email_verified` alone leads to a code by mail |
| FR-036 | Step-up as in [accounts](../../docu/accounts.md#step-up-once-more-for-what-matters), for idp's own pages, and for programs through `max_age` and `acr_values`. Administrative rights rest until the account is protected and has used its strongest factor for this session within the last 15 min | US2.6 (T14) |
| FR-037 | Mail on a sign-in from a browser not seen before | US5.4 |

### OpenID Connect for programs (T1, T4, T5, T7, T8)

| | Requirement | Accepted when |
|---|---|---|
| FR-040 | Endpoints as in [contracts/http.md](contracts/http.md). Code flow only | the conformance suite passes: Basic OP, Config OP, logout started by the program, back-channel logout |
| FR-041 | Redirect and logout addresses are compared exactly; `https` only, `http` for localhost | US1.5 |
| FR-042 | PKCE with S256 is demanded; per client it can be lifted, only with a secret; the list shows that | public client without PKCE is refused whatever the setting |
| FR-043 | A code works once, for 60 s, for its client and redirect address. A second use ends the service session that came from it | test uses it twice |
| FR-044 | Pushed requests are offered, and demanded from clients with a key. Opening one binds it to the browser, it yields one code | contract test; the same `request_uri` in a second browser is refused, reloading in the first is not |
| FR-045 | Clients prove themselves by secret (stored as hash, two may be valid) or key; public clients by PKCE alone. The audience of a client's signature is the issuer, whichever address it uses | an assertion with the internal address as audience is refused |
| FR-046 | Algorithm per client: ES256 or RS256. Never read from what comes in | token with `none`, or HS256 with the public key as secret, is refused where idp reads tokens |
| FR-047 | Claims: `sub, sid, auth_time, acr, amr, nonce`; by scope `email, email_verified, name, preferred_username, groups`. `groups` only those that are allowed for the client | snapshot test per scope |
| FR-048 | Who may use a client: everybody, or assigned people and groups. Default: assigned | US1.4 |
| FR-049 | Back-channel logout to programs that have it, repeated for up to a day, addresses allowed per client | test program that fails twice and then accepts |
| FR-050 | A changed or removed client ends its codes, tokens and service sessions as far as the change concerns them. So does losing access to it: leaving a group, a removed assignment, a removed group | Ada leaves "family": her session at Nextcloud ends in the same transaction, back-channel logout goes out |

### Sessions

| | Requirement | Accepted when |
|---|---|---|
| FR-060 | Sessions at idp and service sessions as in [accounts](../../docu/accounts.md#sessions-and-devices); limits of the [numbers](../../docu/design.md#numbers) | US5 |
| FR-061 | Suspending, deleting, a changed password or removed factor ends sessions, codes and attempts in the same transaction | race test: redeeming a code while the account is suspended never yields a live session |
| FR-062 | Cookies: `__Host-`, `Secure`, `HttpOnly`, `SameSite=Lax`; only hashes in the database | |

### Audit, keys, operation

| | Requirement | Accepted when |
|---|---|---|
| FR-070 | Audit as in [accounts](../../docu/accounts.md#audit-log), in the transaction of the change | a failing audit insert leaves nothing changed; update and delete are refused by the database; no name or address of a person in any entry |
| FR-071 | Private keys, password hashes, TOTP seeds and upstream secrets are sealed, bound to tenant, row and kind | a value copied to another row does not open |
| FR-072 | Signing keys change by themselves; the next one is published 7 days before | test with a moved clock |
| FR-073 | Start fails with a clear message without a sealing key, with an unknown key id, or with a database user that bypasses row level security. The backup reads with the same user, tenant by tenant | |
| FR-074 | Commands of [operations](../../docu/operations.md#emergency) for this phase: `emergency sign-in`, `emergency end-sessions`, `account suspend/unlock-password/start-over`, `keys rotate`, `seal rotate`, `backup`, `restore`, `backchannel ca` | US4 |
| FR-075 | Encrypted backup every night, with a count of the rows; the journal every minute; restore in the five steps of [operations](../../docu/operations.md#backup-and-restore). The age of both is shown and mailed (36 h, 1 h) | US4.2, US4.4; drill on an empty machine, written into `docu/deployment.md` |
| FR-076 | The rule "nothing that repairs idp needs idp" was tried once with idp switched off | list in [operations](../../docu/operations.md#nothing-that-repairs-idp-may-need-idp) with date |
| FR-077 | idp ends TLS itself under the internal name, with a certificate of its own CA (used from phase 2 on) | a client that knows only this CA connects; one with the LAN's CA does not |
| FR-078 | Only an image whose digest is signed with the release key is rolled out, by hand and by digest; the command that does it checks the signature (T35) | an unsigned digest is refused; a push to the registry changes nothing on the machine |

### Key Entities

Tenant, Account, Address, Factor (password, passkey, app, recovery codes), Upstream and its link, Group,
Invitation, Attempt, Session, Client (program), Service session, Code, Signing key, Audit entry.
Details: [data-model.md](data-model.md).

## Success Criteria *(mandatory)*

- **SC-001**: one program of our own and two finished ones are used with an idp account for two weeks without
  falling back to their own login.
- **SC-002**: signing in with a passkey takes one click and one touch from the program's page.
- **SC-003**: all four conformance plans pass on the released version.
- **SC-004**: idp is restored on an empty machine within 30 min with the written steps, by somebody who did not write them
  (another session).
- **SC-005**: sign-in answers in under 150 ms besides the hash, with 1,000 accounts and 5,000 service sessions; idp needs under
  400 MB.
- **SC-006**: every threat marked phase 1 in the [threat model](../../docu/threat-model.md) names a test that would fail without
  its answer.

## Assumptions

- Dozens of people, not thousands; one machine is enough.
- D1, decided: the address is fixed before the first passkey is made, because it cannot be changed later without
  making all passkeys and all service connections anew.
- A provider that is there already goes on in parallel; no app is moved by force.

## Not in this phase

Second channel, own services with `idp-kit` (002); passwords typed elsewhere (003); roles and policies (004), here there are only
*tenant admin* and "may use this program"; outposts (005); API keys, refresh tokens and `offline_access` (006); pages for tenants
(007); SAML (008).
