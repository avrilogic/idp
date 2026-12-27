# The counterpart in the services

What a service has to contain so that it runs alone, runs with idp by
configuration only, and can move its accounts over and back.

## One account, one keeper

Every account row in a service says who keeps it:

| `kept_by` | Sign-in | Name, address, password, factors |
|---|---|---|
| `here` | as today, the service's own hash and Google link | changed here |
| `idp` | through idp | changed at idp; shown here as a copy |

There is no third state with two valid passwords. The row, its id and everything
that points to it stay the same in both. That is the most important sentence on this
page: tables with money in them, folders named after the account and references
from other programs never notice.

```mermaid
stateDiagram-v2
    here --> idp: move (person proves both sides)
    idp --> here: separate (person signs in at idp afresh)
    [*] --> here: sign-up in the service
    [*] --> idp: somebody from idp comes for the first time
```

**Already there** since [009](../specs/009-sign-up-and-kit/spec.md): an account can be *linked* with somebody at idp and at Google, one each. It stays the
service's own, with or without a password here. The rule for whoever comes back is in the [guide of idp-kit](https://github.com/avrilogic/idp-kit/blob/master/docu/use.md); its
tables are `identities` and `sign_in_attempts`, of which the second is the `idp_attempts` below. What follows is the next step, accounts that idp *keeps*.

Database of the service, added to the template's `account` module:

| Table | New |
|---|---|
| `accounts` | `kept_by`, `issuer`, `subject` (unique together), `disabled_at`. The address is unique among accounts kept `here` only: the copy of one from idp must never collide and hold up the events |
| `sessions` | `sid`: idp's session, from which this one came |
| `idp_attempts` | sign-ins on their way: nonce, state, verifier, hash of the browser's cookie, purpose, expected `sub` when somebody signs in again |
| `idp_state` | two rows of text that the kit reads and replaces: rights (since [004](../specs/004-permissions/spec.md)), and what is announced, live and ended ([the rule](confirmed-sign-in.md#the-rule-as-states)), with epoch, number of the last event and freshness |

## The port in the template

The `account` module stays the place where people sign in. It gets one port for
"somebody else keeps accounts", named after what the module needs. Without
configuration there is none, and nothing else changes: same pages, same contract.

```rust
// core/src/account/ports.rs
/// Somebody else who keeps accounts and vouches for sign-ins.
#[async_trait]
pub trait Keeper: Send + Sync {
    /// Begins a sign-in in the browser: where to send it, what to remember.
    async fn begin(&self, wish: &Wish) -> Result<(Attempt, Url)>;
    /// Begins one with e-mail and password typed here.
    async fn begin_here(&self, wish: &Wish, email: &str, password: &Secret, from: &Client) -> Result<Typed>;
    /// Redeems what the browser brought back.
    async fn redeem(&self, attempt: &Attempt, code: &str) -> Result<Vouched>;
    async fn change_password(&self, sid: &str, current: &Secret, next: &Secret) -> Result<PasswordChange>;
    async fn end_session(&self, sid: &str) -> Result<()>;
}
pub enum Typed { Code(Attempt, String), InBrowser(Attempt, Url) }
```

```go
// internal/account/ports.go
type Keeper interface {
	Begin(ctx context.Context, w Wish) (Attempt, *url.URL, error)
	BeginHere(ctx context.Context, w Wish, email string, password Secret, from Client) (Typed, error)
	Redeem(ctx context.Context, a Attempt, code string) (Vouched, error)
	ChangePassword(ctx context.Context, sid string, current, next Secret) (PasswordChange, error)
	EndSession(ctx context.Context, sid string) error
}
```

Events come the other way: the kit's poller calls use cases of the module
(`announced`, `ended`, `disabled`, `renamed`). The rule "live only when announced
and redeemed agree" is a method of the aggregate, tested with a table, in both
languages. The kit only transports and checks signatures; it decides nothing.

A second, separate port is for rights: `check(who, action, thing, circumstances)`. Two
adapters: `own` evaluates the service's own manifest with roles from its own
database (this is what runs without idp), `idp` evaluates the bundle. A service that had roles before
[compares](permissions.md#one-account-one-source-of-rights) both for a while. Handlers
always ask by action, never `if admin`. What needs a [step-up](accounts.md#step-up-once-more-for-what-matters) is
asked for in the same place, with and without idp.

| Setting | Meaning |
|---|---|
| none | the service keeps all accounts, as today |
| `<PREFIX>_IDP`, `_IDP_FILE` | one line from idp, with which the service [connects itself](programs.md#one-line-for-programs-with-idp-kit) and makes its own key. Replaces the next three |
| `<PREFIX>_IDP_ISSUER` | `https://id.example.org`; turns it on |
| `<PREFIX>_IDP_CLIENT_ID`, `_IDP_KEY_FILE` | the service's name and private key |
| `<PREFIX>_IDP_BACKCHANNEL_URL`, `_IDP_BACKCHANNEL_CA_FILE` | the internal address for everything the service itself asks, and the certificate of idp's own small CA, the only one trusted there. No default: without them the service does not start, because the public way would quietly take the place of the independent one |
| `<PREFIX>_IDP_ACCOUNTS` | `both` (default: old accounts go on, new ones come from idp) or `idp` (sign-in only through idp) |

A command `create-admin` stays in every service, works without idp and is the emergency
door. A service with idp uses it on demand: the account is kept `here` and ends by itself after
a day (`--for 24h`). A permanent local admin with only a password would be the weakest door of
the whole installation, and one that idp does not see.

### idp-kit

A [repository of its own](https://code.jeanavril.com/jean/idp-kit): Go module and Rust crate. Version 0.1 ([009](../specs/009-sign-up-and-kit/spec.md), 2026-12-25) is the OpenID Connect client and
the test provider; 002 adds the rest. Contents: OpenID Connect client, poller, freshness, bundle and evaluation,
manifest upload. And
**a test idp**: a real HTTP server in the test process that behaves badly on
request: announcement late, missing, for somebody else, signed with the wrong key;
revoked before the callback; old bundle; no answer. No mocks, as the constitution demands.
One set of JSON cases (tokens, events, decisions) is run by the Go and the Rust
kit, so they cannot drift apart.

## E-mail and password, typed in the service

Jean, the author, wants this to stay possible. OAuth's old password grant is out ("must not be
used", RFC 9700): it knows no second factor and no way to say "go to the browser".
Its successor for apps of the same owner, *OAuth 2.0 for First-Party
Applications*, has both and is what we use. It is a draft (04), so only idp and
the kit speak it, and both can change together. We go further than it advises: it is written
for programs on phone and desktop and wants typing only where a redirect gets in the way
(sections 1 and 1.1). Here the browser is at hand. That is the price of this wish, and the
reason why it is kept small:

**Only plain accounts can do this** ([two kinds](accounts.md#ways-to-sign-in)), and never
administrative ones. A protected account goes to the browser after the password. A service
never sees a code from the app: with password and code in hand, a compromised service
could sign in at idp itself while it shows "wrong code", and then add a passkey of its own.

KataLab, the author's learning platform, stands for any service here and below.

```mermaid
sequenceDiagram
    participant B as Browser, sign-in page of KataLab
    participant S as KataLab
    participant I as idp
    B->>S: SignIn(e-mail, password), the call that exists today
    S->>S: account kept here? then as today, idp hears nothing
    S->>I: challenge: password, PKCE, nonce, client address, signed with the service's key
    alt right, plain account
        I-->>S: code
    else right, but protected, administrative or switched off
        I-->>S: go to the browser, with a prepared request
        S-->>B: "Continue at id.example.org"
    end
    Note over S,I: from here the same as every sign-in:<br/>redeem the code, wait for the announcement
```

- **The password passes through and stays nowhere.** In the kit it is a type that
  cannot be printed, logged or serialized and is wiped after the call. No retry in
  the background.
- **It opens this service only.** No session at idp comes from it, so KataLab
  cannot use it to get into another one silently.
- **Wrong password** and "no such account" look the same. "Go to the browser" is said
  only after the right password.
- **Not for everybody:** the service must be marked for it, the account must be plain, and
  everybody can turn it off for themselves (*only sign in at id.example.org*).
- **Too many wrong ones** through one service: typing pauses there (the administrators hear of it, once a day at most) and the page says "Continue
  at id.example.org". So nobody can close the door for the others by guessing.
- **Passkeys** are used on idp's page only. They are bound to its address, and that is
  their strength.

What it costs is [T18](threat-model.md#services-outposts-tenants): a compromised
service sees what is typed into it, and a plain account has nothing else. With the password it can
sign in at idp and everywhere this person may go; a mail about a new browser, or about a network where the
password was not typed before, is all that tells.
Whoever minds takes a passkey, which ends this for them. An alternative was considered: the page of the service
sends the password straight to idp, past its own backend. It protects against careless
logging, not against a compromised service, since that also writes the page;
and it would have to know beforehand who keeps the account. So the simple way it is.

### Who maintains the data

On the account page of the service, name, address and password carry a line: *Kept by
id.example.org*, with a button that opens the right place there. The service's backend
refuses to change these fields itself (`failed_precondition`), whatever the page shows.
Changes made at idp arrive as events.

### Typing the password again for something sensitive

Everybody whom idp keeps goes to idp's page for that and comes back to the same place, plain accounts too: a
[step-up](accounts.md#step-up-once-more-for-what-matters) that the service could fill in itself would prove nothing about the person. An account kept `here` types this service's own password.

### Changing the password in the service

Only where typing it there is allowed, so for plain accounts; otherwise the button leads to idp.

1. The person enters the current and the new one.
2. The service passes both to idp with its key and the `sid`. idp checks that this
   session is live, belongs to this service and this account, then the current password,
   with the same limits as a sign-in.
3. In one transaction: new hash; **all other sessions of the account end**, at idp and
   in every service; events; audit entry with the name of the service.
4. Mail to the person: "Changed through KataLab. This was not you? …"
5. The session in which it happened goes on.

The service keeps no hash of it. For accounts kept `here` nothing changes: the password
is that service's own.

## Moving an account that exists

### What is there

Services that grew one by one differ, and whoever moves them meets the same things again and again:

- **Hashes:** argon2id in the usual text form, with settings that differ from service to service, or
  scrypt. As long as they carry their parameters, they can be taken over
  unchanged.
- **Ids:** uuid, text, numbers. Some services have no usable e-mail address.
- **Addresses that nobody confirmed**, almost everywhere.
- Where there is a Google login, it is linked by Google's subject. That is the same for one Google account
  in every project, as Google documents it; a check with two projects of one's own comes before
  relying on it.

### Proof, not resemblance

| Seen | Worth |
|---|---|
| Same e-mail address | a **hint**: "There may be an account of yours in KataLab." Nothing more |
| Signed in there, or its password known | proof for **that** account |
| Code sent to the address and typed in | proof for the **address**, not for an account somebody made with it |
| Signed in with the same Google account on both sides | proof for both. What a service only *says* about a Google account is a hint: otherwise it could plant one |
| An admin says so | counts, is marked as such, the person gets a mail |

Otherwise somebody who once registered in some service with your address would share your
central account, or you theirs. This is known as pre-hijacking and was found in at
least 35 of 75 large sites (USENIX Security 2022).

### The move

It begins in the service, where the person is signed in anyway.

```mermaid
sequenceDiagram
    participant P as Ada
    participant S as KataLab
    participant I as idp
    P->>S: Move my account (signed in, password typed again)
    S->>I: pushed request with its purpose: address, name, hash,<br/>administrative or not
    I-->>S: one-time address
    S-->>P: to idp, with a cookie that marks this browser
    alt Ada has no account at idp
        I->>P: code by mail to the address
        P->>I: code, then her KataLab password once
        I->>I: account made; the hash fits, so it is taken over
    else Ada has one
        P->>I: signs in there as always
        I->>P: Connect KataLab's account ada@… with this one?
        P->>I: yes. KataLab's password is not taken
    end
    I-->>P: back to KataLab, as an ordinary confirmed sign-in
    P->>S: callback, same browser
    S->>S: one transaction: kept_by = idp, subject,<br/>old hash deleted, all other sessions end
```

- **The same address in several services with different passwords:** the first one moved
  brings its password along. Every further one is connected by signing in on both sides,
  and its old password ends.
- **A hash that comes with an offer is worthless until its owner types the fitting password
  at idp**, in the browser that has just confirmed the address. Otherwise a compromised
  service could plant a password it knows under your address, and you would confirm it
  with a click. If it does not fit, a new password is chosen and the hash is dropped.
- **Two local accounts in one service** cannot be connected with one account at idp. The
  second one is told so. Merging them is that service's own business.
- **Google-only accounts** have no hash; they sign in at idp with the same Google account, or choose a password there.
- **Without an address**: the way "Ada has one", after an admin has
  invited her at idp.
- **Nobody is forced at once.** With `both`, whoever is not moved goes on as before and sees the
  offer after signing in. Mass import without the people is not offered.
- **Roles** do not come along by themselves: an administrator gives them at idp, and `compare` shows
  whoever was forgotten ([permissions](permissions.md#one-account-one-source-of-rights)).
- **API keys, connections of agents, files** belong to the local account and stay. They
  stop when it is disabled; a service that lacks such a switch gets it
  before it joins. New keys are made [at idp](agents.md), once the service reads them from there.

Somebody comes from idp to a service for the first time, and there is an account with the
same address, kept `here`: it is **not** taken over. "There is already an account with
this address. Sign in with its password once to connect them."

### Undoing it

*Separate from id.example.org*, on the service's account page, at any time:

1. The person signs in at idp again, with their strongest factor, for this one purpose.
2. They choose a password for this service.
3. In one transaction: `kept_by = here`, the link is removed, all other sessions end. idp sends a mail, and forgets
   the connection when the service no longer names the account in its [comparison](../specs/003-accounts-from-services/contracts/http.md#in-the-comparison).

The sign-in at idp is the point. Without it, a thief with a cookie of the service, or somebody who is about
to be suspended, could take the account out of idp's reach for good. For the same reason it is
refused for a suspended account, while idp cannot be reached, and in a service that is set to
`_IDP_ACCOUNTS=idp`.

**Everybody at once**, should idp be given up: a command on the service's machine. It works without
idp; people get a link by mail to choose a password, or one from the admin.

The old hash is not kept for this. When idp took it over, it is the hash of the central
password, and a stolen database of one service would let somebody guess at it.

Nothing in the service's data moves in either direction, therefore undoing is always possible.
