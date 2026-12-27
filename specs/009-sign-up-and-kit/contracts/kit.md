# Contract of idp-kit 0.1

Names in Rust; Go has the same with its own spelling. The kit knows OpenID Connect and nothing about accounts, pages, cookies or databases.

```rust
pub struct Settings { pub issuer: String, pub client_id: String, pub client_secret: Secret, pub redirect: String }

/// What the person wants to do there.
pub enum Wish { SignIn, SignUp, Again }

impl Provider {
    /// Checks the settings. Opens no connection.
    pub fn new(s: Settings) -> Result<Provider, Wrong>;
    /// Where to send the browser, and what to keep until it is back.
    pub async fn begin(&self, wish: Wish) -> Result<(String, Trip), Refusal>;
    /// Who came back. `query` is the callback's, as it arrived.
    pub async fn finish(&self, trip: &Trip, query: &str) -> Result<Person, Refusal>;
}

/// Stays on the service's side, in its database.
#[derive(Serialize, Deserialize)]
pub struct Trip { pub state: String, pub nonce: String, pub verifier: String }

pub struct Person {
    pub issuer: String,
    pub subject: String,
    /// Only if the provider says that it is confirmed.
    pub email: Option<String>,
    pub name: Option<String>,
}

pub struct Refusal { pub kind: Kind, /* for the log only */ pub reason: String }
pub enum Kind { Cancelled, Unavailable, Invalid }

/// A path of this site, or "/".
pub fn own_path(next: &str) -> &str;
```

- `finish` takes the callback's query and nothing else. There is no function that accepts a token from elsewhere (FR-106 of 002).
- The scopes are always `openid email profile`. A service that needs no address ignores it.
- An address that is not confirmed is not handed over, so no service can forget to look.
- Finding the attempt that belongs to a browser is the service's part; `finish` compares the `state` once more.

## How a wish becomes a request

| Wish | `create`/`login` announced | otherwise |
|---|---|---|
| `SignIn` | no `prompt` | `select_account`, as the template sends to Google today |
| `SignUp` | `create` | as `SignIn` |
| `Again` | `login` | `select_account` |

## Cases

`cases/*.json`, read by both test suites. A case says what is spoiled and what has to come out.

| File | Holds |
|---|---|
| `tokens.json` | other issuer, other audience, several audiences without `azp`, foreign `azp`, expired, not yet valid, wrong and missing nonce, no `sub`, `alg` none and HS256, unknown key, signature of another key; key changed since the last look: fine |
| `answers.json` | foreign `iss`, missing `iss` though announced, other `state`, `error` of each kind, no code, code and error together |
| `discovery.json` | other issuer inside, endpoint on `http`, secret only in the form, nothing announced, nonsense, too large |
| `paths.json` | what `own_path` lets through, with tabs, backslashes, `//` |
| `people.json` | address confirmed, not confirmed, `email_verified` missing or a text, no name |

## The test provider

`oidctest` (Go package), feature `testing` (crate). A real server on localhost: whoever comes is signed in at once as the person set before.
Switches: down, other key, spoil the token's claims, spoil the answer, announce this or that. It counts requests and shows the last one.
