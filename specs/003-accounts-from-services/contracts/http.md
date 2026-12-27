# Accounts from services, on the wire

Everything here is for programs with [events](../../002-confirmed-sign-in/contracts/http.md). A program that keeps nothing secret cannot use it. The two
endpoints with passwords exist at the **internal address** only (in development everywhere). Both take a form
(`application/x-www-form-urlencoded`) and the program's proof as at the token endpoint. Answers are JSON.

## Typing address and password in the program

`POST /oauth/challenge` (`authorization_challenge_endpoint` in the discovery document), after the draft *OAuth 2.0 for First-Party Applications*.

| Parameter | |
|---|---|
| those of a pushed request | `redirect_uri`, `scope`, `code_challenge`, `code_challenge_method=S256`, `nonce`; no `response_type` needed. `max_age`, `acr_values`, `prompt` are not for here |
| `username`, `password` | as typed; the address only |
| `client_ip` | **needed**: the address of the browser, for the limits against guessing |
| `user_agent` | what the browser calls itself, for the list of sign-ins |

| Answer | Then |
|---|---|
| 200 `{"authorization_code": "…"}` | redeem it like any code, with the same `redirect_uri` and verifier. The announcement comes as always |
| 400 `{"error": "redirect_to_web", "request_uri": "…", "expires_in": 90}` | the password was right (or typing pauses for this program): send the browser to `authorization_endpoint?client_id=…&request_uri=…`. The page there has the address filled in. The same nonce, verifier and redirect address go on |
| 400 `{"error": "access_denied"}` | wrong password **or** no such account; nobody can tell which |
| 400 `{"error": "unauthorized_client"}` | not allowed for this program |
| 429 `{"error": "slow_down"}` | too many wrong ones from this browser's network, or too many people at once |

`redirect_to_web` comes for a protected account, for one that is administrative anywhere, and for one whose owner signs in at idp only. After 100 wrong
passwords in an hour through one program it comes for everybody, without a look at the password.

## Changing the password in the program

`POST /oauth/password` (`idp_password_endpoint` in the discovery document) with `sid` (of the session in which the person is), `current_password`, `new_password`, `client_ip`.

| Answer | |
|---|---|
| 200 `{}` | changed. Every other session of the account ends, everywhere; this one goes on |
| 400 `{"error": "redirect_to_web", "location": "https://id…/account"}` | not for this account: lead the person there |
| 400 `{"error": "access_denied"}` | the current one is wrong |
| 400 `{"error": "weak_password", "error_description": "…"}` | for people: what is wrong with the new one |
| 400 `{"error": "invalid_grant"}` | there is no such session of this program |
| 400 `unauthorized_client`, 429 `slow_down` | as above |

## Moving an account to idp

An ordinary pushed request (`POST /oauth/par`) with these parameters more:

| Parameter | |
|---|---|
| `idp_purpose=move` | |
| `move_email` | the account's address in the program; needed only if the person has no account at idp |
| `move_name` | to fill in |
| `move_hash` | its password hash, argon2id or scrypt in the usual text form (`$argon2id$v=19$m=…`, `$scrypt$ln=…,r=…,p=…$salt$hash`); no other, up to 64 MiB and 4 passes, or N 2^17 |
| `move_administrative=true` | the account administers something in the program |

`unauthorized_client` if moves are not allowed for this program. The person proves at idp who they are, by signing in or by a code to `move_email` and then the
password from the program, and says yes to the connection. Then the browser comes back as after any sign-in, and the ID token says `"idp_purpose": "move"`.
**Only with this claim** the program hands the account over; it does so in one transaction: kept by idp, `sub`, old hash deleted, all other sessions ended.

## Separating it again

A pushed request with `idp_purpose=separate` (and `login_hint` if wanted). idp demands a fresh sign-in, asks once more, writes a mail to the person, and the ID token says
`"idp_purpose": "separate"` and names the same `sub`. Then the program lets the person choose a password, and keeps the account itself again.
The next comparison no longer names the account, and idp forgets the connection.

## In the comparison

`POST /events/compare` takes three fields more:

```json
{ "sessions": ["…"], "accounts": ["…"], "all_accounts": true, "administrators": ["<sub>", "…"], "kept_here": 12 }
```

| Field | |
|---|---|
| `all_accounts` | `accounts` are all that the program connects with idp. Whoever is missing is no longer connected (if they are not signed in there and did not come just now). Without it nobody is forgotten |
| `administrators` | those of them who administer something there. Leave the field out if the program takes its rights from idp. When it changes, compare again |
| `kept_here` | how many accounts the program still keeps itself, for the administrators of idp |

## `login_hint`

Any request may carry it: the address that the sign-in page fills in.
