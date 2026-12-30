# Contract: events and comparison

All paths are served at the **internal address** only (in development at the public one, too), as those for rights. `issuer` in every token and event is the
public address. Built on Shared Signals Framework 1.0, CAEP 1.0, RISC 1.0, RFC 8417 and RFC 8936; what is ours is marked **own**.

## Where things are

`GET /.well-known/ssf-configuration`

```json
{
  "spec_version": "1_0",
  "issuer": "https://id.example.org",
  "jwks_uri": "https://idp.internal:8861/events/keys",
  "delivery_methods_supported": ["urn:ietf:rfc:8936"],
  "configuration_endpoint": "https://idp.internal:8861/events/stream",
  "status_endpoint": "https://idp.internal:8861/events/status",
  "verification_endpoint": "https://idp.internal:8861/events/verify",
  "poll_endpoint": "https://idp.internal:8861/events/poll",
  "comparison_endpoint": "https://idp.internal:8861/events/compare",
  "authorization_schemes": [{ "spec_urn": "urn:ietf:rfc:6749" }],
  "default_subjects": "ALL"
}
```

`poll_endpoint` and `comparison_endpoint` are **own**. An idp without this answers 404: the program then has no confirmed sign-in.

## The program's token

`POST /oauth/token` with `grant_type=client_credentials` and `scope=ssf.read ssf.manage`, the program proving itself as with a code (secret or key; one that proves
nothing gets `invalid_client`).

```json
{ "access_token": "…", "token_type": "Bearer", "expires_in": 600, "scope": "ssf.read ssf.manage" }
```

Another scope: `invalid_scope`. None: both. All answers of this endpoint carry `Idp-Epoch: 1766570000` (**own**).

Everything below takes `Authorization: Bearer <token>`. A missing or old one: 401 with `WWW-Authenticate: Bearer error="invalid_token"`; then get a new one, once.

`ssf.read`: poll, status, reading the stream. `ssf.manage`: compare, verify, open and close a stream.

## Asking for events

`POST /events/poll`, JSON (RFC 8936, 2.4):

```json
{ "maxEvents": 100, "returnImmediately": false, "ack": ["0197f0….118"], "setErrs": { "0197f0….119": { "err": "invalid_key", "description": "…" } } }
```

- `ack` and `setErrs` both take the events away. `setErrs` goes to idp's log.
- `returnImmediately: false` (the default) waits up to 25 s for something. With acknowledgements and no events there is an answer only then, too.
- At most 4 questions of one program wait at the same time, the fifth gets 429.
- `maxEvents` 0 to 1000, default 100. 0: only acknowledge, answered at once.

```json
{ "sets": { "0197f0….120": "eyJ…", "0197f0….121": "eyJ…" }, "moreAvailable": false }
```

`Idp-Events: <epoch>.<number>` (**own**): the number of the last event of this stream, whether it is in the answer or not. The time at which the question was asked is the
time up to which the program knows everything, if the answer holds everything after what it has (up to this number).

No stream, or a closed one: 404 `{"error": "no_stream"}`: compare.

### An event

A JWT with the header `{"alg": "ES256", "typ": "secevent+jwt", "kid": "…"}`, signed with an **events key** from `jwks_uri`. No `exp`.

```json
{
  "iss": "https://id.example.org",
  "aud": "postgate",
  "iat": 1766570000,
  "jti": "0197f0….118",
  "idp_number": 118,
  "txn": "<nonce of the request>",
  "sub_id": {
    "format": "complex",
    "user": { "format": "iss_sub", "iss": "https://id.example.org", "sub": "0197…" },
    "session": { "format": "opaque", "id": "<sid>" }
  },
  "events": { "https://schemas.openid.net/secevent/caep/event-type/session-established": { "event_timestamp": 1766570000, "acr": "phr", "amr": ["swk", "user"] } }
}
```

- `idp_number` (**own**): events of a stream are numbered one after the other, without a gap. **Order counts, not the order in `sets`.**
- `txn` stands only in `session-established`, and only if the request had a `nonce`.
- `iat` and `event_timestamp` say when it happened.

| Event (`https://schemas.openid.net/secevent/…`) | `sub_id` | Content beside `event_timestamp` |
|---|---|---|
| `caep/event-type/session-established` | complex: user and session | `acr`, `amr` |
| `caep/event-type/session-revoked` | complex: user and session | |
| `risc/event-type/account-disabled` | the user, as `iss_sub` | nothing of this account goes on at this program: closed at idp, or not allowed there any more |
| `risc/event-type/account-enabled` | the user | |
| `risc/event-type/account-purged` | the user | gone for good |
| `caep/event-type/token-claims-change` | the user | `claims`: all of `name`, `preferred_username`, `email`, `email_verified` that the program asked for with its scopes; what is missing is empty now |
| `ssf/event-type/verification` | the stream: `{"format": "opaque", "id": "<stream_id>"}` | `state` |

Another type: take it, acknowledge it, do nothing.

## Comparing (**own**)

`POST /events/compare`, JSON, at most 4 MB:

```json
{ "sessions": ["<sid>", "…"], "accounts": ["<sub>", "…"] }
```

All sessions of idp's people that the program holds, live or announced, and all accounts of idp's that it knows.

```json
{
  "stream": "0197f0…",
  "epoch": 1766570000,
  "number": 121,
  "sessions": [{ "sid": "…", "sub": "…", "acr": "phr", "amr": ["swk", "user"], "txn": "…", "live": false }],
  "accounts": [{ "sub": "…", "state": "open", "claims": { "name": "Ada", "email": "ada@example.org", "email_verified": true } }]
}
```

- The picture as of event `number`. Everything up to there is taken away, the program goes on with the next one.
- `sessions`: all of this program at idp. `live` is false, and `txn` there, while the code is not redeemed **or the program has not named the session**: comparing takes the
  announcement away that the callback may be waiting for, so the picture has to say it once more.
- `accounts`: everybody who has been at this program, and those that were asked for. `state` is `open`, `closed` (as `account-disabled`), `gone` for whoever idp has deleted for good,
  however long ago, or, for a name that idp has never heard, `unknown`. Somebody who is gone is named until the program has cleared up: until a comparison with
  [`all_accounts`](../../003-accounts-from-services/contracts/http.md#in-the-comparison) does not name them any more ([018](../../018-open-deletions/spec.md)). `claims` as in `token-claims-change`; only for people who have been there.
- idp ends the sessions of this program that are redeemed, older than 6 minutes, and not in the list.
- It opens a stream if there is none.

## The standard's administration of a stream

For receivers that are not ours. There is one stream per program at most.

| | |
|---|---|
| `GET /events/stream`, also with `?stream_id=` | the configuration: a list without, one with an id; 404 if there is none |
| `POST /events/stream` | opens it: 201 with the configuration, 409 if there is one |
| `DELETE /events/stream?stream_id=` | closes it: 204 |
| `GET /events/status?stream_id=` | `{"stream_id": "…", "status": "enabled"}` |
| `POST /events/verify` `{"stream_id": "…", "state": "…"}` | 204; an event `verification` follows. Once a minute at most, else 429 |

## What the program concludes

The rule, in the kit (`watch`). It keeps, as one text in the program's store: `epoch`, `number`, `fresh_at`, its sessions by `sid`, its accounts by `sub`.

- **An event** is applied if its number is the next one; a lower or equal one is acknowledged and ignored; a higher one is a **gap**.
- Acknowledged is what is in the store.
- **Compare** after: a start, a gap, a new higher `epoch`, 404, an event that cannot be read (it goes into `setErrs`), more than an hour without an answer that holds everything, and once a day.
- A lower `epoch` than the one it knows: take nothing, trouble (T23).
- **A session** is `announced`, `live` or `ended`; `ended` is final and forgotten after a day. An end for a `sid` that it does not know makes one that has ended.
  `announced` for more than 2 min without the callback: ended.
- In a comparison: one that it has, announced up to `number` or in an earlier epoch, and that is not in the picture, is over. One that is not redeemed yet and
  unknown is announced.
- **Confirm** (at the callback, after the ID token was checked): waits up to 5 s for the announcement with this `txn` (= nonce). `sid`, `sub` and `acr` have to be the same.
  Then `live`, in the store before it answers. Otherwise refused, and the session never opens.
- **Fresh** is the start of the last question whose answer held everything, by the program's own clock.

| Age of *fresh* | New sign-ins | Ordinary things | What is sensitive |
|---|---|---|---|
| up to 1 min | yes | yes | yes |
| up to 15 min | no | yes | yes |
| up to 24 h | no | yes | no |
| older | no | no: rests | no |

An account that is closed, gone or unknown: nothing, whatever the age.
