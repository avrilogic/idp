# Contract: outposts

What an outpost asks idp stands at the **internal address** only (in development at the public one, too). What a reverse proxy asks an outpost stands at the outpost's own address,
plain HTTP on the same machine.

## Joining

The line of [012](../../012-pairing/contracts/http.md), made for an outpost: `https://id.example.org/#at=idp.internal:8861&ca=…&key=idpp_…`. It works once, for 15 minutes.

`POST /oauth/register` as there, with `Authorization: Bearer idpp_…` and `DPoP`, and

```json
{ "software_id": "idp-outpost", "software_version": "1.4.0", "redirect_uris": ["https://outpost.invalid/"], "token_endpoint_auth_method": "private_key_jwt", "jwks": { "keys": [{ }] } }
```

The addresses say nothing: they are only there because the form wants some. 201 with `client_id: "outpost:<id>"` and the addresses as they came. The same key again: the same answer. Without
`Authorization`, with a key that is known: the same answer, so that an outpost can ask whether idp still knows it; unknown: 401 `invalid_token`.

A line of an outpost brought by a program, or the other way round: 401 `invalid_token`.

## Which hosts (**own**)

`POST /outpost/hosts`, with `DPoP`: a proof (RFC 9449, 4.2) with the outpost's key for this request, at most a minute old, good for one use.

```json
{ "have": "1766570000.7", "wait": 25, "software_version": "1.4.0" }
```

All three may be missing. Without something newer it waits, up to `wait` seconds (25 at most), then 204. At most 4 wait at the same time, the fifth gets 429.

```json
{
  "epoch": 1766570000,
  "version": 8,
  "id": "0198…",
  "name": "home",
  "hosts": [
    {
      "client_id": "wiki.example.org",
      "host": "wiki.example.org",
      "name": "Wiki",
      "free": ["/health", "/api/*"],
      "headers": { "user": "Remote-User", "groups": "Remote-Groups" },
      "sensitive": false,
      "people": { "0197…": { "user": "ada", "name": "Ada", "email": "ada@example.org", "groups": ["family"] } }
    }
  ]
}
```

- `people`: who has been at this host and may use it, by `sub`. `user` is the username, or the e-mail address of who has none (a username never has an `@`). `groups`: those of their groups
  that may use the program, and no others.
- An outpost takes nothing with a lower epoch, or a lower version in the same epoch. It asks again after a pause, as if idp had not answered.
- 401 `invalid_token`: idp does not know this key. The outpost was removed, or joined anew elsewhere: it drops its hosts and sessions.
- 400 `invalid_dpop_proof`: the proof is no use, for example because the clocks differ. Nothing is dropped.

For its hosts the outpost proves itself as any program with a key (`private_key_jwt`, the host's `client_id`): `/oauth/par`, `/oauth/token`, `/events/poll`, `/events/compare`
([002](../../002-confirmed-sign-in/contracts/http.md)). For any other `client_id`: `invalid_client`.

## What a proxy asks

| | nginx (`auth_request`) | Caddy (`forward_auth`), Traefik (`forwardAuth`) |
|---|---|---|
| Address | `GET /auth/nginx` | any method, `/auth/forward` |
| What the request was | `X-Original-URL` (whole address), `X-Original-Method` | `X-Forwarded-Proto`, `-Host`, `-Uri`, `-Method` |
| Whose it is | `Cookie` as it came | the same |

Each address reads its own headers and no others. One that is missing or there twice: 400, and the proxy lets nobody through.

400 also, at a free path too, if the client sent a name that an app may read as one of those [below](#headers-for-the-app), though it is written otherwise: `X-Idp_User`, `X.Idp.User`.

| Answer | nginx | Caddy, Traefik |
|---|---|---|
| goes through, also a free path | 200 with the headers below | the same |
| nobody is signed in, a page was asked for | 401, `X-Idp-Location: https://<host>/.idp/start?to=…` | 302 there |
| nobody is signed in, something else was asked for | 401 with an empty `X-Idp-Location` | 401 |
| the host is not one of this outpost's | 403 | 403, a page |
| idp has said nothing for too long, about its sessions or about its hosts, or the outpost has not joined | 503 | 503, a page |

A page is a `GET` or `HEAD` with `Sec-Fetch-Mode: navigate`, or without that header and with `Accept` naming `text/html`.

### Headers for the app

In every answer with 200, empty if there is nothing:

| | |
|---|---|
| `X-Idp-Id` | the person, `sub`: never changes, never given to anybody else |
| `X-Idp-User` | username, or e-mail address |
| `X-Idp-Name`, `X-Idp-Email` | as at idp, now. Characters beyond ASCII are UTF-8 |
| `X-Idp-Groups` | names, with `,` between them; a `,` inside a name becomes a space |
| `X-Idp-Assertion` | the token below |
| the names that the host was given | the same values as user, name, e-mail, groups |

**The proxy removes these names from every request before it sets them.** An answer of the outpost cannot take away what a client sent.

### The assertion

A JWT, `{"alg": "ES256", "typ": "idp-host+jwt", "kid": "…"}`, for apps that want proof that a request came through the proxy. Keys: `https://<host>/.idp/keys` (JWKS); fetch them again when a `kid` is unknown.

```json
{ "iss": "https://wiki.example.org/.idp", "aud": "https://wiki.example.org", "sub": "0197…", "preferred_username": "ada", "name": "Ada", "email": "ada@example.org", "groups": ["family"], "iat": 1766570000, "exp": 1766570060 }
```

## What a browser asks

Below `/.idp/` on each host; the proxy passes it on without asking, with `X-Forwarded-Proto` and `X-Forwarded-Host`.

| | |
|---|---|
| `GET /.idp/start?to=/page` | to idp, and later back to `to`: a path on this host, anything else becomes `/` (FR-407) |
| `GET /.idp/callback` | from idp. Opens the session: `Set-Cookie: __Host-idp_outpost=…; Path=/; Secure; HttpOnly; SameSite=Lax` |
| `GET /.idp/logout` | a page that asks |
| `POST /.idp/logout` | ends the session here and goes to idp, which asks whether to sign out there |
| `GET /.idp/keys` | the keys of the assertion |

Everything else there: 404.
