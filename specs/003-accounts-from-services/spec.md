# Feature Specification: Accounts from services

**Created**: 2026-12-24 · **Status**: built in 1.0.0, [plan](plan.md) · **Needs**: 002, [decision D3](../../docu/design.md#decisions-that-are-jeans)

**Input**: "if one has an account in the service already and wants to move it to the IdP", "allow signing in at the services with
e-mail and password directly; say in each service that the IdP looks after the data; changing the password in the service
changes it at the IdP"

Design: [services](../../docu/services.md). KataLab in the stories is the author's learning platform, mailgate his program for mail accounts.

## User Scenarios & Testing

### User Story 1 - Typing the password where one always did (Priority: P1)

1. **Given** an account kept by idp, **When** Ada types address and password at KataLab, **Then** she is in, through a confirmed
   sign-in, and has no session at idp or elsewhere.
2. **Given** a [protected](../../docu/accounts.md#ways-to-sign-in) account, with a passkey or an app, **Then** after the right password she is sent
   to idp with her address filled in. KataLab has no field for a code.
3. **Given** an account that manages idp or any connected service, **Then** the same.
4. **Given** a wrong password, **Then** the answer is the same as for an unknown address.
5. **Given** *only sign in at idp* is on, **Then** the right password leads to idp, too.

### User Story 2 - Moving an account (Priority: P1)

1. **Given** an account at KataLab and none at idp, **When** Ada moves it, **Then** she signs in with the same password as before, everything she
   had at KataLab is there, and the account page says who keeps it.
2. **Given** accounts with the same address and different passwords at KataLab and mailgate, **When** both are moved, **Then** the first password
   counts for both, and each step asked for proof of both sides.
3. **Given** an address that belongs to somebody else at idp, **When** the move is tried without that person's sign-in, **Then** nothing is
   connected.
4. **Given** an offer from a service with a hash whose password Ada does not know, **When** she confirms the address, **Then** the hash is
   not taken (T18, T25).
5. **Given** the link of a move opened in another browser, **Then** the service does not finish it.
6. **Given** an offer that names a Google account, **When** Ada has not signed in with it at idp, **Then** it is not linked.

### User Story 3 - Changing the password in the service (Priority: P2)

1. **When** Ada changes it at KataLab, **Then** it is changed everywhere, all other sessions at idp and in services end, a mail comes, this session
   stays.
2. **Given** a protected account, **Then** the button leads to idp instead.

### User Story 4 - Going back (Priority: P2)

1. **When** Ada separates, **Then** she signs in at idp afresh, chooses a password for KataLab, gets a mail, and idp has no session there.
2. **Given** only a cookie of KataLab, **When** a thief tries it, **Then** the sign-in at idp stops them (T38). The same for a suspended
   account, and while idp is away.
3. **Given** idp is given up, **When** the command runs in the service, **Then** everybody can get in again without idp.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-201 | Challenge endpoint as in the draft for first-party apps; the service proves itself with its key; allowed per service, off by default. Two answers: a code, or "go to the browser" | contract test for both |
| FR-202 | Only for plain accounts without administrative rights anywhere, and not for those who switched it off; said only after the right password | US1.2, 1.3, 1.5 |
| FR-203 | Limits also per service: 100 wrong ones per hour, then typing pauses for this service, whose page sends people to idp, and the admins get a mail (T11, T19) | after 100 wrong ones, everybody still gets in through idp |
| FR-204 | The kit's password type cannot be printed, logged or serialized | test tries each; a crash dump is not covered |
| FR-205 | `kept_by`, `issuer`, `subject` beside the unchanged id. No foreign key, file name or outside reference changes | dump before and after differs in the account's row and its sessions only |
| FR-206 | An offer lives 15 min, works once, is bound to the browser by the service's cookie | US2.5 |
| FR-207 | Neither addresses nor what a service says about a Google account connect; proofs as in [services](../../docu/services.md#proof-not-resemblance) | the pre-hijacking cases again, across two services |
| FR-208 | Hashes: argon2id and scrypt as they exist here, limits in [accounts](../../docu/accounts.md#ways-to-sign-in); own form at the next sign-in | one real hash of each service's code |
| FR-209 | An imported hash counts only after its password was typed at idp in the browser that confirmed the address | US2.4 |
| FR-210 | Fields kept by idp are refused by the service's backend, shown with *kept by* | |
| FR-211 | Password change passed on with `sid`, current password and factor; ends all others in one transaction | US3; race with a sign-in under way |
| FR-212 | Going back needs a sign-in at idp with the strongest factor for this one purpose, and a new local password. The old hash is deleted with the move | US4.1, US4.2; no hash is left in the service's database |
| FR-213 | Command "take all accounts back" in every service with the kit | US4.3 |
| FR-214 | Google's subject is the same in two of our Google projects | tried once by hand before a move relies on it |
| FR-215 | An administrator sees how many accounts are moved, and can invite the rest | |
| FR-216 | A service reports for each connected account whether it is administrative there: in the offer, at the first sign-in, when it changes, in the comparison | an admin of KataLab types the password at mailgate: sent to idp |

## Success criteria

- All people of a service who sign in within a month have moved, or have said no, without a request for help.
- No lost row in any service: counts and sums before and after are equal.

## Not here

Moving without the person; merging two accounts inside a service.
