# HTTP endpoints of phase 1

If program or redirect address is wrong, the program gets no answer: the browser goes to `/problem?reason=` with one of the words
`unknown-program`, `redirect-address`, `request-over`, `unreadable`. `/denied` and `/signout` are the other pages for people.

On the tenant's public host; those marked ○ also under its internal name, where nothing else exists. JSON errors as the standards write them; pages for people are the web app.
Everything else goes through Connect (`proto/idp/v1`).

| Endpoint | Standard | Client proves itself | Notes |
|---|---|---|---|
| ○ `GET /.well-known/openid-configuration` | Discovery 1.0 | no | in public also under `/.well-known/oauth-authorization-server` (RFC 8414). Under the internal name it names internal addresses for all that a program asks for itself |
| ○ `GET /oauth/keys` | RFC 7517 | no | keys for ID tokens only; may be cached 5 min |
| `GET, POST /oauth/authorize` | OIDC Core (3.1.2.1 demands both), RFC 9207 | no | `response_type=code` only; with `request_uri` from a pushed request, other parameters are ignored. A POST stores the request and redirects to it by GET, since a cross-site POST brings no `SameSite=Lax` cookie |
| ○ `POST /oauth/par` | RFC 9126 | yes | answer lives 90 s, belongs to the browser that opens it first |
| ○ `POST /oauth/token` | RFC 6749, 7636 | yes | `authorization_code` only in this phase |
| ○ `GET, POST /oauth/userinfo` | OIDC Core | access token | |
| ○ `POST /oauth/introspect` | RFC 7662 | yes | only its own tokens |
| ○ `POST /oauth/revoke` | RFC 7009 | yes | |
| `GET /ca`, `POST /oauth/register` | RFC 7591, 9449 | by its key | internal address only: [programs that connect themselves](../../012-pairing/contracts/http.md) |
| `GET, POST /oauth/logout` | RP-Initiated Logout 1.0 | no | asks the person, unless `id_token_hint` names this session. Their yes is a POST with `confirm=yes` from our own page; one from another site goes on as a GET. Ends at the program's address, or at `/signout?done=yes`, with `&back=no` if there was an address that could not be checked |
| `GET /upstream/callback` | OIDC Core, as client | no | a page of the web app; it hands the code to `TryUpstream` or `AddLink` |
| `GET /healthz`, `/readyz` | | no | as in the template |
| `GET /metrics` | | internal address only | |

Out: `backchannel_logout` of programs, upstream providers, mail, the two backup machines. Nothing else is called.

## Connect services

| Service | Without a session | With a session | Tenant admin, strong and fresh |
|---|---|---|---|
| `SignInService` | `BeginAttempt`, `TryPassword`, `TryCode` (app or recovery), `AskPasskey`, `TryPasskey`, `AskUpstream`, `TryUpstream`, `SignOut` | | |
| `JoinService` | `LookAtInvitation`, `AskJoinCode`, `CheckJoinCode`, `Join` | | |
| `RecoveryService` | `AskLink`, `LookAtLink`, `SetPasswordByLink` | | |
| `MeService` | | `GetMe`, `SetName`, `GetPhoto`, `SetPhoto`, `ListSessions`, `EndSession`, `EndOtherSessions`, `StopMyReset`, `Leave` | |
| `VisitService` | `LookAtRequest`: which program waits, for the browser it sent | the programs below each browser: `ListVisits`, `EndVisit` | |
| `AddressService` | | the addresses: list, ask, confirm, primary, remove | |
| `FactorService` | | `GetFactors`; password, passkeys, app, recovery codes and linked accounts | |
| `PeopleService` | | | people, invitations, groups; suspend, remove, bring back, reset |
| `ProgramService` | | | programs, their secrets and keys, access |
| `PairingService` | | | lines with which programs [connect themselves](../../012-pairing/contracts/http.md): make (with a touch), look at, withdraw |
| `UpstreamService` | | | which providers people can sign in with |
| `SettingsService`, `MailService` | | | tenant settings; mail server and test mail |
| `LogService` | | `ListOwnEntries` | `ListEntries` |

A new procedure is closed until `backend/crates/server/src/access.rs` puts it into one of these columns; a test fails for one that is in none.
What is marked "with a session" and changes a factor or address asks for a fresh sign-in (FR-018) with
`permission_denied` and the header `idp-confirm: yes`; the browser signs in once more and repeats the call. The acts of FR-022 answer with the detail `touch_needed` and an id; the browser
asks for the passkey or a code, and sends the act again with that id.
