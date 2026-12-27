# The line, and what a program sends and gets

For the [spec](../spec.md). Two endpoints, at the **internal address only**, like everything a program asks for itself.

## The line

```text
https://id.example.org/#at=idp.internal:8861&ca=47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU&key=idpp_9bXq0J…
```

| Part | | |
|---|---|---|
| before `#` | the issuer, `https` | without the `/` at its end it is the `iss` of all tokens |
| `at` | idp's internal address with its port | exactly one |
| `ca` | SHA-256 of the certificate of idp's own CA (DER), base64url, 43 letters; what `openssl x509 -fingerprint -sha256` prints, written shorter | required. May stand there twice while a CA is changed |
| `key` | the pairing key: `idpp_` and 43 letters, 256 random bits | may be missing: then the program [asks](#asking) |

An unknown part, a doubled `at` or `key`, a missing `at` or `ca`: refused, with the name of the part and never with its content.

In development, where `IDP_PLAIN_HTTP` is on, there is no internal address and no CA. The line is `http://localhost:8840/#key=idpp_…`, and the kit takes `http` for this machine only.

## `GET /ca`

The certificate of the CA as PEM, the same that `idp backchannel ca` prints. No proof is needed, it is public.

The kit fetches it **without checking the certificate of the connection**, says nothing about itself in it, and compares the fingerprint. Only then does it open the connections for
everything else, which trust this CA and check the name.

## `POST /oauth/register`

[RFC 7591](https://www.rfc-editor.org/rfc/rfc7591.html), JSON, at most 8 kB.

```http
POST /oauth/register HTTP/1.1
Host: idp.internal:8861
Authorization: Bearer idpp_9bXq0J…
DPoP: <proof, signed with the program's key>
Content-Type: application/json

{
  "client_name": "Field Notes",
  "redirect_uris": ["https://notes.example.org/auth/idp/callback"],
  "post_logout_redirect_uris": ["https://notes.example.org/"],
  "backchannel_logout_uri": "https://notes.example.org/auth/idp/logout",
  "token_endpoint_auth_method": "private_key_jwt",
  "software_id": "field_notes",
  "software_version": "1.4.0",
  "jwks": { "keys": [{ "kty": "EC", "crv": "P-256", "x": "…", "y": "…" }] },
  "idp_accounts": ["link"]
}
```

| Field | |
|---|---|
| `redirect_uris` | required, at most 20. The rules of today, and all addresses, the two below too, of one origin |
| `jwks` | required, exactly one public key, EC on P-256. A private part in it: refused |
| `token_endpoint_auth_method` | `private_key_jwt` or missing |
| `client_name` | at most 80 letters. Missing: `software_id`, and without that the host of the address |
| `client_id` | only from a program that has connected before and asks what is registered. It is never added again by it: 401 if its key is not known |
| `software_id`, `software_version` | shown as told. `software_id` as in the [manifest](../../004-permissions/contracts/manifest.schema.json) |
| `idp_accounts` | any of `link`, `keep`, `change_here`; others are passed over |
| everything else | passed over, as the RFC demands. **Nothing is ever fetched**, `jwks_uri` and `logo_uri` neither |

**The proof** is a DPoP proof ([RFC 9449](https://www.rfc-editor.org/rfc/rfc9449.html), section 4.2): `typ` `dpop+jwt`, `ES256`, the key in its header is the one in `jwks`, `htm` is `POST`, `htu` this
address, `iat` at most 60 s away, `jti` used once.

### What idp does with it, in this order

```mermaid
flowchart TD
    R[request] --> P{proof holds?}
    P -- no --> E1[400 invalid_dpop_proof]
    P -- yes --> K{is this key the one<br/>of a program?}
    K -- yes --> A[201: what is registered.<br/>Nothing changes]
    K -- no --> T{pairing key?}
    T -- "yes, and open" --> C[program added or renewed,<br/>key used up: 201]
    T -- "yes, but not open" --> E2[401 invalid_token]
    T -- none --> Q{may programs ask?}
    Q -- no --> E3[401]
    Q -- yes --> W["202: waiting, with a code<br/>403: somebody said no"]
```

The second question is what makes it safe to repeat: after a lost answer, after an approval, and when a program wants to know whether its address is still the registered one.

| Answer | Body | Means |
|---|---|---|
| 201 | `client_id`, `client_id_issued_at`, and what is registered now, above all `redirect_uris` | connected. There is no `client_secret` and no `registration_access_token` |
| 202 | `{"code": "WDJB-MJHT", "link": "https://id.example.org/admin/connect?code=WDJB-MJHT", "ends_at": 1798372800, "interval": 5}` | waits for an administrator. Ask again after `interval` seconds, with a new proof |
| 400 | `invalid_redirect_uri`, `invalid_client_metadata`, `invalid_dpop_proof`, each with `error_description` | a mistake in the request; all fields are named |
| 401 | `invalid_token` | the pairing key is used up, too old, withdrawn or unknown; or there is none and programs may not ask. **Not which of them**: that stands in idp's log |
| 403 | `access_denied` | an administrator said no. The kit stops asking |
| 403 | `other_host` | the pairing key was made for another host |
| 413, 429 | 429: `temporarily_unavailable` | too large; too many wait |

`error_description` is for the program's log. It never repeats what was sent.

### The id

Made from the name that an administrator gave with the pairing key, else `software_id`, else the name, else the host: small letters, digits and `-`. If it is taken: `-2`, `-3` … It never changes afterwards.

### Asking

A program without a pairing key waits. The same key gets the same code again, as long as it says the same about itself; if it says something else, the code is another one and the time
goes on. `link` is for a person: the page wants the code, a touch and nothing else. Whoever was refused hears 403 until the 24 hours are over. Once somebody has said yes, the same request is
answered with 201, like any from a key that idp knows.

### Connected anew

A pairing key may be made for a program that is there already. Then the program keeps its id, its name and who may use it. The new key counts and nothing that it had before; addresses that it tells come on top.

## What it asks afterwards

[Discovery](../../001-accounts-and-oidc/contracts/http.md) at the internal address names internal addresses for everything a program asks for itself, and the public ones for the browser (sign in, sign out). `issuer` is always
the public one. From then on the program proves itself with its key (`private_key_jwt`) and pushes its requests.

## Limits

| What | Limit | Why |
|---|---|---|
| Pairing key | 1 h; 15 min, 1 day, 7 days | a week is for a deployment that is prepared |
| Open pairing keys | 20 | more is a mistake |
| Wrong pairing keys | none. The log has one entry for each key that was refused, however often it is tried | 256 bits need no limit; the log does |
| Waiting programs | 20, 3 from one network address, 24 h | T47, T48 |
| Code | 8 letters out of `BCDFGHJKLMNPQRSTVWXZ`, unique among those that wait | RFC 8628, 6.1 |

## Cases for both kits

`cases/line.json`: each part missing, doubled, unknown, spoiled; `http`; a path or a query before `#`; spaces and line breaks around it, as they come from copying. `cases/pairing.json`: what the test idp does and
what the kit has to do: other CA, right CA with another name, no answer after it has connected, 401, 403, 202 and then 201, another address registered than its own.
