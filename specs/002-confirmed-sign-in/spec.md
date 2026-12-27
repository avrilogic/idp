# Feature Specification: Confirmed sign-in and idp-kit

**Created**: 2026-12-24 · **Status**: built in 1.0.0, [plan](plan.md) · **Needs**: 001, [009](../009-sign-up-and-kit/spec.md)

**Input**: "an internal way of signing in that does not rely on cryptography alone, but confirms the sign-in to the service
internally" and "a counterpart in the template"

The design with message flow, states and reasons: [confirmed-sign-in](../../docu/confirmed-sign-in.md); port and
settings: [services](../../docu/services.md#the-port-in-the-template).

Three repositories: idp (streams), `idp-kit` (begun in 009 with the OpenID Connect client; here the event stream and the Svelte package), and the starter template (port and
tables, both backends). First service, and the example below: postgate, the author's inbox for reports.

## User Scenarios & Testing

### User Story 1 - A sign-in with two legs (Priority: P1)

Ada opens postgate, is sent to idp, touches her passkey and is in postgate.

1. **Given** all works, **When** she comes back from idp, **Then** postgate has a session, and its row says announced and redeemed.
2. **Given** the announcement is 2 s late, **Then** she is in after 2 s.
3. **Given** it never comes, **Then** she is not in after 5 s, the page says why, and *Health* shows it at idp and in the service.
4. **Given** a perfectly signed ID token without an announcement, **Then** no session.
5. **Given** an announcement without a code, **Then** no session.
6. **Given** the announcement names another `sid` or account, **Then** no session, and idp ends the one it had.

### User Story 2 - Out means out (Priority: P1)

Ada ends all sessions at idp; postgate, open in another tab, is closed.

1. **Given** a connected service, **When** she does it, **Then** the next request there is refused within 2 s, and an open live stream is
   cut.
2. **Given** a revocation that overtakes the sign-in, **Then** the sign-in fails for good.
3. **Given** the page at idp, **Then** it shows for each service: confirmed, or not reached since when.

### User Story 3 - idp is away (Priority: P1)

1. **Given** idp off for an hour, **Then** signed-in people go on working, sensitive actions say what is missing, new sign-ins say that
   the identity service is away, and an admin made on the spot with `create-admin --for 24h` can sign in.
2. **Given** more than 24 h, **Then** nothing works through these sessions; **When** idp returns, they work again without signing in.
3. **Given** a revocation during the outage, **Then** it takes effect within 5 s of the first successful poll.
4. **Given** Bob was suspended while postgate was away and the event is lost, **Then** the comparison locks his account and his
   API key there.

### User Story 5 - Somebody interferes (Priority: P1)

1. **Given** a thief polls with postgate's key and acknowledges a `session-revoked`, **When** postgate polls next, **Then** it sees the
   missing number, is not fresh, compares, and the session ends (T6).
2. **Given** somebody at idp takes the address of another account that postgate keeps itself, **Then** the stream goes on for
   everybody (T37).
3. **Given** a proxy or DNS entry for the internal name that leads elsewhere, with a valid certificate of the LAN's CA, **Then** postgate
   refuses the connection (T30).
4. **Given** an old copy of idp comes back after a restore elsewhere, **Then** postgate takes nothing from it (T23).

### User Story 4 - The same project without idp (Priority: P1)

1. **Given** a project from the template without `IDP` settings, **Then** all its tests pass unchanged and no page mentions idp.

### User Story 6 - Once more for what matters (Priority: P1)

Jean: "one may be signed in, but for anything critical to security one has to type the password
once more". Design: [step-up](../../docu/accounts.md#step-up-once-more-for-what-matters).

1. **Given** Ada signed in this morning, **When** she deletes an organisation in postgate, **Then** she is asked for her strongest
   factor, comes back to the same dialog with everything still filled in, and it goes on.
2. **Given** she does something sensitive again within 15 min, **Then** she is not asked.
3. **Given** a plain account and an action that needs a second factor, **Then** the page leads her to add a passkey or the app.
4. **Given** only a stolen cookie, **Then** everyday things work, sensitive ones do not.
5. **Given** a project without idp, **Then** the same dialog asks for the service's own password.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-101 | idp offers a Shared Signals transmitter with poll delivery: configuration, poll, status, verification. One stream per service | the Go and the Rust kit work with it; a foreign SSF receiver library or the conformance suite, if it covers this, too |
| FR-102 | Events are written in the transaction of their cause and stay until acknowledged, at most 30 days. Numbers per stream have no gaps and follow the commits: the stream's row is locked for the next number, several streams in the order of their ids | killing idp between commit and delivery loses nothing; 50 changes at once: numbers without gap, no deadlock |
| FR-103 | Events are signed with a key of their own in a key set of its own, `typ: secevent+jwt`, no `exp` | an event is refused as ID token, an ID token as event |
| FR-104 | `session-established` carries `txn` = nonce, `sid`, `sub`, `acr`, `amr` | |
| FR-105 | The kit decides nothing: the rule is an aggregate of the `account` module, in Go and Rust, with the states and table of the design | one JSON file of cases runs in both |
| FR-106 | Tokens are taken only from the answer to a code. There is no function in the kit that accepts one from elsewhere | review; API has none |
| FR-107 | Service rows are locked per `sid`, `ended` is final | test with both orders and at the same time, 1,000 rounds in under a minute |
| FR-108 | Freshness is measured with the service's own clock from the start of the last poll that returned everything | clock of idp moved by an hour: no change |
| FR-109 | Comparison of sessions **and accounts** as of an event number, as in the [design](../../docu/confirmed-sign-in.md#after-a-gap): after an hour without contact, a missing number, a new `epoch`, an unreadable event, at start, daily | an old database copy of the service is started: sessions ended since are gone before the first request is answered; a sign-in that is under way during a comparison survives it; US3.4 |
| FR-110 | Whole-account events also stop API keys and open streams of the account | postgate: the API key of a suspended person is refused within 2 s |
| FR-111 | Service to idp uses the internal address and trusts only idp's own CA, given at registration. Without both settings the service does not start. In tokens, events and client assertions the issuer stays the public address | a certificate of the public or the LAN's CA for the same name is refused there; US5.3 |
| FR-112 | A test idp in the kit, a real server, with switches for each misbehaviour above | used by the template's tests |
| FR-113 | One module per concern in the template; without settings no connection is opened | US4 |
| FR-114 | One process at a time applies events, in the order of their numbers; lower or equal ones are acknowledged and ignored | two processes, events delivered twice and in reverse: same end state as in order |
| FR-115 | `epoch` in the answers of stream and token endpoint; the service refuses a lower one | US5.4 |
| FR-116 | An event that can be read but not stored is acknowledged, logged and shown in *Health*; an unreadable one makes the channel not fresh until a comparison succeeded. The address of an account kept by idp is not unique in the service | US5.2 |
| FR-117 | API keys of accounts kept by idp follow the time limits of sessions; `sensitive` is refused for them after 15 min | with idp off for 20 min and for 25 h |
| FR-118 | `create-admin --for` makes an account that ends by itself | after the time, sign-in and sessions are refused |
| FR-119 | Step-up in the template and the kit: a handler names the level it needs; the answer `sign_in_again` leads to one dialog for the whole app; only the same account raises the session (T39); 15 min, this session only. Works with accounts kept `here` as well | US6; without a manifest, a service lists its sensitive actions in code |

## Success criteria

- 99 of 100 revocations take effect within 2 s in a week of normal use; the page shows the measured value.
- The announcement is there before the browser in 95 of 100 sign-ins.
- A new project from the template signs in through idp with five settings and no code.

## Not here

Passwords typed in the service, moving accounts (003): in this phase an account at postgate is connected by an admin or by signing in on
both sides. Policies (004).
