# Implementation Plan: Signing up through idp, and the kit

**Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

Written after reading six programs that had been connected by hand, and the template. Built the same day; what became different is [at the end](#different-in-the-end).

## Summary

The template can do nearly everything already, for Google: known person in, unknown person with invitation or open sign-up gets an account,
the same address takes over nothing. So nothing new is built beside it. The Google adapter becomes a list of providers, the protocol moves
into a kit that Go and Rust share, and idp learns to show *Open an account* first.

```mermaid
sequenceDiagram
    participant B as Browser
    participant S as Service
    participant I as idp
    B->>S: BeginSignIn(provider, sign_up)
    S->>S: row in sign_in_attempts
    S-->>B: address, cookie
    B->>I: prompt=create
    I->>B: Open an account: code by mail, name, password
    I-->>B: back with a code
    B->>S: /auth/idp/callback
    S->>S: takes the row, it is gone
    S->>I: code, secret, verifier
    I-->>S: ID token
    S->>S: the rule
    S-->>B: signed in
```

## What six connections taught

| Lesson | Goes to |
|---|---|
| The button must leave the web app's router, else the sign-in goes in circles | FR-918 |
| The signature is checked although the token comes over TLS; no HMAC algorithms | FR-902 |
| The secret is sent in one way only, for a code works once; a dead provider must not hold everybody up; a provider for tests that lies on request | FR-903, FR-904, FR-907 |
| Linking asks for the password: a stolen cookie must not open a second door | FR-916 |
| An attempt counts once; the last way in cannot be removed; a page of its own between coming back and being connected | FR-913, FR-916, US2 |
| Unlinking ends the other sessions; a locked account links nothing | FR-916 |
| Attempts that wait in memory are ended by a deployment; in a cookie the browser holds what it need not | FR-913 |
| TypeScript was needed once, and is small enough | no kit for it |

Each of the six wrote between 200 and 1,000 lines for this, plus as many for tests.

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| Package or copied code? | package for the protocol, copied code for the rest | the protocol is the same everywhere and dangerous to get wrong, a fix reaches all by an update. Pages, tables and rules differ from project to project; a package for them would grow switches |
| Where does the kit live? | own repository, as designed | versions of its own; services must not depend on idp's repository |
| Libraries | Go: `go-oidc` and `oauth2`, as today. Rust: `jsonwebtoken`, `reqwest`, as in idp | `openidconnect` was left aside in idp already ([versions](../../docu/versions.md)); the best tested client of the six becomes the crate |
| Where do attempts wait? | in the service's database | survives a deployment; needs no key to seal a cookie; [002](../../docu/services.md#one-account-one-keeper) needs this table anyway |
| Unknown person presses *Sign in* | a page that asks, no account | US2. Whoever pressed *Sign up* and lacks nothing is not asked |
| Checkbox "account for all services" at a service? | two ways side by side | with a checkbox the service would have to pass a password on to idp; that is [003](../003-accounts-from-services/spec.md) with everything it costs |
| Google by hand in Rust, without signature | goes, the kit does it | one way to check, for all |

## Technical Context

**Kit**: Go 1.27, Rust edition 2024. Dependencies as above, looked up again when added. License MIT.

**Publishing**: 0.1.0 to package registries of our own, one for Go and one for Rust; CI and `Dockerfile` of the template learn them.
**Limit:** a project whose code is meant for strangers can only use the kit if they can fetch it from there, too.

**Template**: contract `starter.v1.AccountService` changes without a grace period, for a template has no users. Projects made before are not touched.

**Testing**: rule as a table; stores against PostgreSQL; the kit against its test provider; stories through the contract for both backends; once by
hand with a local idp in the browser, with one new project of each kind.

## Constitution Check

| Principle | Result |
|---|---|
| I simple | a dependency more, the protocol code of both backends less. One page, one table and three calls more, for US2 |
| II core | the rule and its states in `account`; the kit behind the port `Provider`; no transaction open while the provider is asked |
| III contract | everything begins over Connect; plain HTTP is the callback alone |
| IV trust | addresses from settings only, no redirects, time and size limits; the page's texts never come from an address |
| V real tests | the test provider is a real server; no mocks |
| VI versions | looked up when added |

## The rule

A pure function of the module `account`: what was wished, who came back, what the store knows. Its table is its test.

| Wish | Person linked here | Else | Result |
|---|---|---|---|
| sign in, sign up | yes | | session |
| sign up | no | address confirmed, free, and sign-up open or invitation fits | account, link, session |
| sign in, sign up | no | anything else | *newcomer*: the page of US2 |
| link | to nobody | account has no link with this provider | linked |
| link | to this account | | nothing changes, fine |
| link | to another account | | refused: `taken` |
| link | to nobody | account is linked with another person there | refused: `already` |

*Newcomer* offers opening an account under the same conditions as the second row, and connecting always.

## Data

`0003_providers.sql`, the same file in both backends:

| Table | Columns |
|---|---|
| `identities` | `issuer`, `subject` (key), `account_id`, `email` (as it was when linked, for the page), `created_at`; one per account and issuer |
| `sign_in_attempts` | `token_hash` (key, of the cookie), `provider`, `wish`, `account_id` (linking), `session_hash` (linking), `invitation_hash`, `next`, `trip` (jsonb), `person` (jsonb, empty until the person is back), `expires_at` |

`google_identities` is copied into `identities` with the issuer `https://accounts.google.com` and dropped. Coming back takes the row away in one statement;
a newcomer gets a new row with a new cookie. Expired rows go when a new one comes. The limit counts per client address and not in total, else one person could close this door for all.

## Contract

| Call | Session | Does |
|---|---|---|
| `GetSignInOptions` | no | `providers` (id, label), `open_sign_up` |
| `BeginSignIn(provider, sign_up, invitation, next)` | no | address to go to, sets the cookie |
| `BeginLink(provider, password)` | yes | the same for linking |
| `GetNewcomer` | cookie | provider's label, address, name, whether the address is taken, whether an account may be opened |
| `JoinAsNewcomer(name)` | cookie | account, link, session |
| `LinkNewcomer(email, password)` | cookie | link, session; wrong ones count like every sign-in |
| `ListLinks`, `Unlink(provider)` | yes | replace `GetGoogleLink`, `UnlinkGoogle` |

Pages: *Sign in*, *Sign up* and *Account* show the list of providers; new is `/welcome` for newcomers. `webui/src/lib/account/google.ts` becomes `provider.ts`.

## idp

`Prompt::Create` in `core/src/provider/request.rs`; `authorize` sends to `/join` instead of `/signin` and keeps the waiting request, as the link between the two
pages does today; `/join` says so when sign-up is closed; `prompt_values_supported` gets `create`. Rolled out with the next version.
Older versions ignore the value and show the sign-in page, so the order of the rollouts does not matter.

## Order of work

1. **Kit**: Rust and Go from the clients that exist, cases, test provider, 0.1.0.
2. **idp**: `prompt=create`.
3. **Template, core**: rule, attempts, stores, migration, in both languages.
4. **Template, outside**: settings, contract, callback, pages, API tests; registry in CI and image.
5. **Try it**: a project of each kind with a local idp, in the browser; docs.

Steps 1 and 2 do not wait for each other. Everything in 3 to 5 lands in the template as one push.

## Risks

| Risk | Answer |
|---|---|
| Both languages drift apart | the same cases, the same API tests; the template's rule already |
| The kit cannot be fetched during a build | lock files pin it, the runner's caches hold it |
| Google behaves differently from idp | one real sign-in with Google in step 5, by hand |
| A new page confuses | shown only to people without a link; both ways lead in |

## Different in the end

| Planned | Built | Why |
|---|---|---|
| Go on `go-oidc` and `oauth2` | on `go-jose` alone | `go-oidc` hides what the shared cases have to spoil, and asks for keys and endpoints in its own way |
| test provider of the kit as a program, started by the template's API tests | `webui/tests/api/provider.ts`, 100 lines | the tests are in TypeScript, and a provider that keeps nothing lets them run side by side. What a provider can do wrong is tested in the kit |
| registries with an internal CA, which CI and images have to know | registries under `code.jeanavril.com` | a name whose certificate everybody trusts |
| waiting attempts limited per client address | begun ones, 60 in 15 minutes, counted in memory | so no address of a person gets into the database |
| `GetNewcomer` with several yes and no | one answer, `Opening`: allowed, taken, no address, needs an invitation, other address | the page needs one sentence, and combinations that cannot be do not exist |
| 0.1.0 first, then the template | template against the kit on disk, then 0.1.0 | a version is never changed. It paid: the crate's `finish` could not be used on several threads |
