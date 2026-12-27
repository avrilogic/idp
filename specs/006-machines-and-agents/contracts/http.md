# Machines and agents, on the wire

## A key

`idpk_<id>_<secret><check>`: `id` is the 32 hex digits of a UUID, `secret` 32 random bytes in base32 (lower case, no padding, 52 characters), `check` the CRC-32 of
everything before it (the one of zip and Ethernet), its four bytes big endian, 7 characters of base32. So a scanner of repositories can know it without asking anybody. An access token of a connection has the same form
with `idpa_`, a refresh token with `idpr_`. Stored is the SHA-256 of the whole text.

A program gets it as `Authorization: Bearer idpk_…`.

## In the bundle, format 2

`POST /permissions/bundle` with `reads=2` gets a bundle of format 2; with `reads=1` one of format 1 without keys. New in it:

```json
"keys": {
  "0193b2…": {
    "sub": "ada",
    "name": "claude",
    "agent": true,
    "until": 1822176000,
    "actions": ["notebook.read"],
    "secrets": [{ "hash": "<sha-256, hex>", "until": 1814400000 }]
  }
}
```

- `until` of the key is left out if it has no end, that of a secret if it ends with the key.
- `actions` is resolved: levels and chosen names, without `person_only` and without what the program has no more.
- Only keys that have a limit for this program and whose owner is in `people`.
- `secrets` are those that count now, of a connection its access tokens: five at most.
- **No secret that counts, no entry.** A key that is over is left out at the next change; until then `until` ends it to the second.
- Without a key at all, `keys` is `{}`. The rest of the bundle is the same in both formats, and so are epoch and version.
- `used=<id> <id> …` in the form of the next question: the keys that were used here since the last one. idp keeps the time for the page of the owner. Unknown ones are ignored.

### What the kit does

1. **Read the token.** `idpk_` or `idpa_`, 32 hex digits, `_`, 59 characters. If the last 7 are not the check of everything before them: no, without asking anybody. Another beginning
   is not idp's; the program may have keys of its own.
2. **Look it up**: `keys[id]`, with the `id` as it stands in the token. Compare the SHA-256 of the whole text, in hex, with the `hash` of **each** of `secrets`, in constant time.
3. **Look at both ends**: `until` of the secret that fits and `until` of the key. Left out: none. At that second it is over (`now >= until`).
4. **Unknown `id`, or no hash fits**: fetch the bundle once, at once, without waiting for the running question, and look again; then say no. **At most once a second for all tokens together**, else
   anybody can make a program flood idp. A key that is known and over needs no fetching.
5. **Ask the rights** with `who = (sub, key: only actions)`; an empty list allows nothing, and is not the same as no list. Address and time as for a person; when and with what somebody signed in
   counts as unknown.
6. **Freshness as for a person.** Too old for this level: *away*.
7. **Remember the `id`** for `used=`, once it was accepted, and send each once with the next question. Was the question refused, keep them for the next one.
8. **For the log**: name of the owner from the program's own account, and `agent: <name>` or `script: <name>`, as `agent` of the entry says. Not `key`: in the log of a guard that is the program's own key.

Traps:

- **Changing from format 1 to 2.** One version counts for both. A kit that asks with `have=4.118` for a bundle that it holds in format 1 hears "nothing newer". So if what it holds has a lower format than it
  reads, it leaves `have` out, and takes a bundle of the same version if its format is higher. Never one of a lower version.
- idp takes `reads` from the last question. If an older image runs again (`reads=1`), its bundle has no keys, and its people cannot choose it for a new key until the newer one asks again. Two instances of a
  program with different kits take turns in this.
- Every key that is made rings the bell for all programs of the tenant. A program that it does not concern gets no answer: its content is the same.
- **An access token that follows another rings no bell.** It is in the bundle as soon as somebody asks, so a program that does not know it finds it by step 4. Without that step a connection works for an hour and then no more.
- An action that got another name (`renamed`) has both names in `actions` as long as the old one still works, for an older image that goes on or comes back.
- A token is never written down, also not in part, and never taken from an address.
- A refresh token (`idpr_`) at a program is always a mistake: no.

## OAuth for agents

The issuer is `<issuer>/agents`.

| Address | |
|---|---|
| `GET /.well-known/oauth-authorization-server/agents` | the metadata: `issuer`, `authorization_endpoint`, `token_endpoint`, `revocation_endpoint`, `code_challenge_methods_supported: ["S256"]`, `client_id_metadata_document_supported: true`, `token_endpoint_auth_methods_supported: ["none"]`, `grant_types_supported`, `scopes_supported: ["read", "change"]`, `authorization_response_iss_parameter_supported: true` |
| `GET /agents/authorize` | `client_id`, `redirect_uri`, `response_type=code`, `code_challenge`, `code_challenge_method=S256`, `state`, `scope`, `resource` |
| `POST /agents/token` | `authorization_code` with `code_verifier`; `refresh_token`. Answers `access_token` (an hour), `refresh_token`, `expires_in`, `scope` |
| `POST /agents/revoke` | RFC 7009: ends the connection |

- `resource` names the program: the origin of one of its redirect addresses, with any path. Without a program there that reads format 2 and lets this person in: `invalid_target`. Two at one origin: the same.
- Nobody signed in: first to the sign-in page, and back. Then the question is kept for 15 minutes for this browser, and the page `/connect?request=…` reads the document.
- What cannot be read or is longer than 8 kB ends on a page of idp, `/problem`. What is wrong with an app that could be checked goes to its redirect address, with `error`, `state` and `iss`; a document that cannot be checked never does.
- The document of the client: at `https`, with a path; its `client_id` equals its address letter by letter, `redirect_uris` has the one that is asked for (exactly; `http` only for loopback, there with any port), auth method `none` or left out. Read from public addresses only, at the address that was checked, no redirects, 5 kB, 5 s, 5 times for one question and 8 at once.
  Only in development (`IDP_PLAIN_HTTP`) also over `http` and from the own machine.
- The person chooses *read* or *change*, actions by name, or both, and until when (a year at most). `scope` only says what is preselected. The answer names what was given.
- The access token works **only at the program**, never at idp. The one exception is [`/agents/wish`](#a-wish), and there for its own program only.
- `resource` in the call for tokens may be left out; if it is there, it must name the program of the connection.
- A refresh token works once. For 30 seconds after that it still gives new tokens, since the answer can be lost on the way. Later the connection ends and its owner gets a mail. So does a code that comes a second time.
- **Of the refresh tokens that were given for the same one, only one may go on.** Once a second one of them is used, two have the connection: it ends, with a mail. So an app that asked twice keeps one answer and forgets the other.
- At most 60 refreshes of a connection in an hour, then 429 with `slow_down`. The token stays good.
- 90 days after its use a refresh token is forgotten, with those that were given beside its successor and never used. Whoever brings one then gets `invalid_grant` as ever, but nothing ends by it and nobody gets a mail.
- Five access tokens of one connection count at once; the oldest ends when a sixth is made.

## A wish

`POST /agents/wish` with the key as bearer, or the access token of a connection, JSON `{ "resource": "https://notes.example.org/mcp", "action": "page.edit", "why": "…" }` (public address, 8 kB, `why` up to 500 characters).

Which program is said in one of two ways, never in both: `resource`, the address that the program names in its metadata (RFC 9728), found as at `/agents/authorize`; or `program`, its id at idp, for whoever knows it.

| Answer | `error` | Means |
|---|---|---|
| 202 | | written down, or it waits already |
| 400 | `invalid_request` | it cannot be read, or has both `program` and `resource` or neither |
| 401 | | the key does not count |
| 403 | `refused` | no key can do it, the owner has said no within the last 30 days, or a connection asks for another program than its own |
| 404 | `unknown` | no such action, no program or two at this address, or it does not let the owner in |
| 409 | `has_it` | the key may do it already |
| 429 | `too_many` | 20 wait for an answer, or the key has asked 30 times in this hour, whatever the answers were |

The owner sees it under *Account → Keys and agents*.

## AuthZEN

`GET /.well-known/authzen-configuration`, `POST /access/v1/evaluation`, `POST /access/v1/evaluations` as in the Authorization API 1.0, at the **internal address** only. The program asks
with its token of `client_credentials`, scope `access.evaluate`, and only about itself. The scope has to be asked for by name; a token without it gets 403.

| Of the request | Is |
|---|---|
| `subject` | `{"type": "user", "id": "<sub>"}`, or `{"type": "key", "id": "<id of the key>"}` |
| `action.name` | the action of the manifest |
| `resource` | `type` and `id` of the thing, `properties.in` a list of `{type, id}` in which it lies, nearest first; `{"type": "program", "id": "<client id>"}` for the whole program |
| `context` | `address`, `signed_in_at`, `signed_in_with` |

`signed_in_at` is in seconds since 1970, `signed_in_with` is `password`, `second_factor` or `passkey`. What is left out counts as unknown, and so as not met.

`decision` is `true` only for a yes. If not, `context.reason` says why in the words of the kit's answers (`missing`, `rule`, `person_only`, `key`, `not_let_in`, `unknown`, `mistake`, `proof`), or
`unknown_key`: no such key works here. `needs`: yes, once the person has proved it once more, and `context.needs` says how (`again`, `second_factor`, `passkey`). `context.rule` is the id of the rule, for the log.

For several: what stands beside `evaluations` counts for each that does not say it itself; `options.evaluations_semantic` as in the standard; 1000 at most, 256 kB. One that cannot be read gets
`"decision": false` with `context.error`, and does not stop the others.
