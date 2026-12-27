# Feature Specification: Signing up through idp, and the kit

**Created**: 2026-12-25 · **Status**: built in 1.0.0 · **Needs**: 001 · **Comes before**: 002

**Input** (Jean, 2026-12-25, in short): one should also be able to *register* through idp, best once for all services; what we learned while
connecting six services goes into the starter template, so that idp is as easy as possible to connect in future.

[Plan](plan.md) · [contract of the kit](contracts/kit.md)

Three repositories: `idp-kit` (new: a Go module and a Rust crate), the starter template, and a small change in idp. Nothing that runs
today changes: services that are connected already keep their own code until somebody works on them anyway, and an idp stays closed to
strangers until its administrators open the [sign-up](#not-here).

## User Scenarios & Testing

Ada is a person, KataLab stands for any service made from the template.

### User Story 1 - One account for all services (Priority: P1)

1. **Given** a service with open sign-up and an idp with open sign-up, **When** Ada opens *Sign up* at the service, **Then** she sees two ways:
   the account for all services first, an account for this service alone below it.
2. **When** she takes the first, **Then** she is on idp's page *Open an account*, not on its sign-in page; after the code from her mail, name
   and password she is back at the service and signed in, without a further question.
3. **Given** she is signed in at idp already, **Then** the same button brings her straight back, signed in.
4. **Given** an invitation of the service, **When** she uses it with idp, **Then** it is spent, and one for another address is refused.
5. **Given** a second service, **When** she takes the same button there, **Then** she is in without typing anything.
6. **Given** sign-up at idp is closed, **Then** idp says that an account there needs an invitation and offers to sign in; the request keeps
   waiting.

### User Story 2 - Nobody ends up with two accounts by accident (Priority: P1)

The trap in the template today: whoever has an account, forgets to link it and presses the sign-in button of a provider gets a second, empty
one.

1. **Given** an account of idp that nobody has linked, **When** Ada presses *Sign in*, **Then** no account is made. A page says who she is
   there and offers: open an account here, or connect the one she has.
2. **When** she types address and password of her account, **Then** both are connected and she is signed in, in one step.
3. **Given** an account here with the same address, **Then** the page says so and offers only to connect it. It is never taken over.
4. **Given** the provider has not confirmed the address, **Then** no account can be made with it and nothing is said about others.
5. **Given** a closed service and no invitation, **Then** only connecting is offered.

### User Story 3 - Linking and unlinking (Priority: P1)

1. **Given** Ada is signed in, **When** she links idp under *Account*, **Then** she types her password here and signs in there afresh.
2. **Given** an account without a password, **Then** a sign-in of the last 15 min is asked for instead.
3. **Given** the account there belongs to somebody else here, or hers is linked with another, **Then** nothing changes and the page says which.
4. **When** she unlinks, **Then** every other session of hers ends. The last way in cannot be removed.

### User Story 4 - A new project (Priority: P1)

1. **Given** a project fresh from the template, Go or Rust, **When** issuer, client id and secret are set, **Then** buttons, signing up,
   linking and unlinking work, without a line of code.
2. **Given** none of them, **Then** no page mentions idp and no connection is opened.
3. **Given** only some of them, **Then** the service does not start and names what is missing.
4. **Given** Google as well, **Then** both stand side by side and behave the same.

### User Story 5 - The provider misbehaves (Priority: P1)

1. **Given** it is down, **Then** the page says so within 10 s, others who try do not wait behind each other, and the password works.
2. **Given** any answer that does not hold ([cases](contracts/kit.md#cases)), **Then** nobody is signed in, the page shows a plain sentence, the
   reason is in the log.
3. **Given** the service is deployed anew while Ada is at idp, **Then** she comes back signed in all the same.

## Requirements

### idp-kit

| | Requirement | Accepted when |
|---|---|---|
| FR-901 | One client for OpenID Connect in Go and in Rust with the same behaviour: discover, begin, finish. It returns who came back and decides nothing else | the same JSON cases pass in both |
| FR-902 | Checked: `iss` of the answer before anything else (RFC 9207), signature with a key of the provider, allowed algorithms without HMAC, `iss`, `aud`, `azp`, `exp`, `nbf`, `nonce`, `sub`. An unknown key id fetches the keys again, at most every 30 s | one case each, spoiled |
| FR-903 | Discovery is kept for an hour, a failure for 10 s. No redirects followed, 10 s and 1 MB per answer, `https` only, `http` for `localhost` | a test each; 50 at once against a dead provider: one request |
| FR-904 | The secret goes to the token endpoint in the one way that the provider announces, never tried both ways: a code works once | the test provider counts |
| FR-905 | *Sign up* sends `prompt=create` where it is announced; *again* sends `prompt=login`, or `select_account` where `login` is not announced (Google) | |
| FR-906 | What has to be remembered between going and coming is a value that the service keeps on its own side. The kit has no store, no cookie, no page | no such type in the API |
| FR-907 | A test provider, a real HTTP server, that misbehaves on request | the template's API tests use it for both backends |
| FR-908 | Secrets cannot be printed or logged | test formats each type |

### Starter template, both backends

| | Requirement | Accepted when |
|---|---|---|
| FR-910 | Google and idp are two entries of one list of providers; Google's own adapters are gone | architecture test; no code names a provider except settings and icon |
| FR-911 | People are known by issuer and `sub`. Google links that exist survive the migration | a database of the version before, migrated, signs in |
| FR-912 | What comes back is judged by one rule in the core ([table](plan.md#the-rule)), without SQL or HTTP | the table is the test, in both languages |
| FR-913 | Attempts are rows, found by the hash of a cookie, for 15 min, used once; at most 60 waiting for one client address. Nothing of it is in the browser but the cookie: `HttpOnly`, `Lax`, over https `__Host-` | callback in another browser, twice, late: refused; US5.3 |
| FR-914 | Everything begins with a call of the API, not with an address: sign in, sign up, link. Only the callback is plain HTTP | no `GET` begins anything |
| FR-915 | An account is made only with a confirmed address, by the rules of the service (open, or invitation). Same address, never the same person | US2.3, US2.4 |
| FR-916 | Linking asks for the password here and a fresh sign-in there. Unlinking ends all other sessions | US3 |
| FR-917 | Errors reach the page as codes, the words are in the web app | an address with a made-up code shows the general sentence |
| FR-918 | The browser leaves the app for the provider by `location.assign`, never through the router | clicked in the built app; through the router the sign-in goes in circles |
| FR-919 | Settings: `STARTER_IDP_ISSUER`, `_IDP_CLIENT_ID`, `_IDP_CLIENT_SECRET` / `_FILE`, and `_IDP_LABEL`, which may be missing. All of the first three or none | US4.2, US4.3 |

### idp

| | Requirement | Accepted when |
|---|---|---|
| FR-930 | `prompt=create` as in *Initiating User Registration via OpenID Connect 1.0*: whoever is not signed in gets *Open an account* instead of *Sign in*; whoever is goes straight back. Not together with other values. Announced in the discovery document | API tests; US1.2, US1.3, US1.6 |

Threats touched ([threat model](../../docu/threat-model.md)): T7 and T8 (answers mixed up, code injected), T9 (takeover by address), T13 (somebody else's
attempt), T14 (a stolen cookie is not enough to link), T15 (the provider's account). No new one.

## Success criteria

- A new project signs people up through idp with four settings and no code, in Go and in Rust.
- From the button at the service to being signed in there: one page at idp, no page in between.
- No OpenID Connect is left in the template: the protocol is in the kit and nowhere else.

## Not here

| | Where |
|---|---|
| Opening an idp and its programs for everybody | up to whoever runs it. Before: a privacy page, and the programs open to everybody |
| One password for all, moving accounts, changing the password from a service | [003](../003-accounts-from-services/spec.md) |
| "Out means out" in every service at once | [002](../002-confirmed-sign-in/spec.md). Until then a session at a service lives on after the account at idp is closed |
| Roles and rights | [004](../004-permissions/spec.md) |
| Rewriting services that are connected already | when they are worked on |
| A kit for TypeScript | only one project would use it, and a client of 200 lines does there |

*Later*: a mail to the owner when something was linked, once the template's accounts send mail at all; connecting on the page of US2 with
another provider instead of a password.
