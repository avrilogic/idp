# Mail

The module `mail` sends plain-text mail over SMTP with STARTTLS. No other
module imports it.

## Turning it on

| Variable | |
|---|---|
| `IDP_SMTP_HOST` | server with port, e.g. `mx.example.org:587`; empty: nothing is sent |
| `IDP_SMTP_USER`, `IDP_SMTP_PASSWORD` / `_FILE` | the mailbox's login |
| `IDP_MAIL_FROM` | the sender, e.g. `Idp <no-reply@example.org>`; required with a server |
| `IDP_SMTP_PLAIN` | `true` allows a server without encryption; development only |

Without `IDP_SMTP_PLAIN` the server must offer STARTTLS. *Administration →
Settings* shows the server and the sender, never the login, and sends a test
mail.

In development `docker compose up -d mail` starts Mailpit: point the service
at `localhost:1025` with `IDP_SMTP_PLAIN=true` and read the mails on
http://localhost:8025. The API tests do the same (`mailsTo` and `fromMail` in
`webui/tests/api/client.ts`).

## The outbox

```mermaid
flowchart LR
    A[a module] -- its own port --> L[letters.rs<br/>the texts]
    L --> O[(mails<br/>sealed)]
    O -- at once, then every minute --> M[mail server]
```

A mail is written into the table `mails`, sealed like a password, and sent in
the background. If the mail server refuses or is away, idp tries again after 1,
2, 4 … 60 minutes, until the mail is of no use any more:

| Mail | Worth sending for |
|---|---|
| code | 10 minutes |
| link to the way back | 1 hour |
| news about the account | 3 days |
| invitation | 14 days |

When somebody signs in with a browser that the account has not seen, they get a mail with
time, browser, network address and a link to their browsers. Not for the first browser of an
account: there is nothing to compare it with. What the browser calls itself is written by
whoever signs in, so only names from a list get into the mail.

Nobody waits for the mail server: by the time, they could tell whether there was
a mail, and so whether there is an account. The program's log names the subject
of a mail that failed, never the address.

**While mail is down, signing in works.** Inviting, codes and links are worth
nothing without the mail, so they ask the mail server first and say that no mail
can be sent. Nothing is left half done.

## Sending from a module

A module that sends mail does not import `mail`. It declares the port it needs, in
its own words, and `server/src/letters.rs` connects it. That file holds every text
idp sends:

```rust
// core/src/account/ports.rs
pub trait Post: Send + Sync {
    /// Tells people about their account; it has happened already.
    async fn tell(&self, t: TenantId, to: Vec<String>, news: News);
    /// Refuses if no mail can go out; asked before what is worth nothing without one.
    async fn ready(&self) -> Result<()>;
    async fn send(&self, site: &Site, to: &str, letter: Letter) -> Result<()>;
}
```
