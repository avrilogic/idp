# Protocols and the confirmed sign-in

## Which protocols, in which order

1. **OpenID Connect** (phase 1). Authorization code with PKCE, discovery, key
   set, userinfo, revocation, introspection, logout started by the service, and
   back-channel logout. Nearly everything that can use a central login speaks
   it. The rules are those of OAuth 2.1 (still a draft) and
   RFC 9700: exact redirect addresses, PKCE, codes once, `iss` in the answer, no
   implicit flow, no password grant. A finished program with a secret that cannot
   do PKCE can be let off, one by one; the admin list shows it as weaker.
2. **Confirmed sign-in** (phase 2), for services that contain `idp-kit`. It is
   OpenID Connect in a strict form plus an event stream.
3. **SAML** (phase 8), only when an app has nothing else. SAML
   signs parts of an XML document, and which part was signed is misread again and
   again; authentik itself had such a hole in 2026 (CVE-2026-47201). As the
   provider side we would mostly write signed XML and hardly read any, which is
   the less dangerous half.

A finished program and an own service use the same endpoints. The difference is
a setting of the client:

| | Finished program | Own service (`idp-kit`) |
|---|---|---|
| Start | ordinary authorization request | request pushed beforehand (RFC 9126), the browser carries only a reference |
| Proves itself with | secret, or key | key (`private_key_jwt`) |
| Signature of ID tokens | RS256 or ES256, as it can | ES256 |
| End of a session | back-channel logout, if it can | event stream |
| Confirmation over the second channel | no | **required** |

## What Jean asked for

> an internal way of signing in that does not rely on cryptography alone,
> but confirms the sign-in to the service internally (by an event, for example)

Put as a rule: **a valid signature alone never signs anybody in.** The service
also needs to hear it from idp, over a connection it opened itself.

### What exists, and what each one already does

| Standard | Confirms the sign-in to the service? | Tells it about the end? | Verdict |
|---|---|---|---|
| Code flow with PKCE | **Yes, more than its reputation.** The browser carries only a code; the service fetches the result from idp itself, over TLS, with its own key. The signature is the second lock there, not the first | no. The service's session then lives 30 days on its own | the base |
| Introspection (RFC 7662) | yes, at every request | at once | every click asks idp; an outage stops everything; RFC 7662 itself describes that caching trades this freshness away. Good for few, sensitive calls |
| Back-channel logout | no | yes, pushed | the service needs an open door; a lost message is not repeated for long ("should not retransmit"), and nobody notices the gap |
| CIBA | yes, by poll or push | no | made for signing in on another device; our browser is right here |
| Shared Signals with CAEP (final since 2025) | **has an event `session-established`** | yes: `session-revoked`, `credential-change`, `account-disabled` and more | exactly the channel. Leaves open what a receiver concludes from silence |

So nothing has to be invented. The code flow is the first leg, a Shared Signals
stream the second. Ours are three rules on the receiving side:

1. No session without both legs (below).
2. Silence is not "all is well": every copy knows when it was last complete
   ([freshness](#when-the-channel-is-down)).
3. After a gap, compare everything ([after a gap](#after-a-gap)).

### What the second leg really adds

Honest answer, because it costs work:

| Attack | Code flow alone | With the second leg |
|---|---|---|
| Signing key of ID tokens stolen | already harmless in the plain code flow, as long as a service takes ID tokens from idp's own answer only. One careless place that accepts one from the browser, and the attacker is everybody | the forged token has no matching announcement: refused, and seen |
| Somebody sits between browser and idp with a valid certificate (whoever has the machine at the edge can: [T30](threat-model.md#running-it)) | sees passwords and codes on the public way; can answer as idp if the service uses the same way | service and idp talk over the internal address, where idp ends TLS itself and the kit trusts only the certificate it was given at registration. No proxy, public CA or DNS entry can stand in |
| Code stolen and played into another browser | stopped by PKCE and the state cookie | also: the announcement names the transaction it belongs to |
| Session cookie of a service stolen, account suspended, password changed | the thief stays up to 30 days | out within seconds |
| idp itself taken over | lost | **lost as well.** Announcement and token come from the same machine. Nothing in this design protects a service against idp |

The biggest gain is the last but one line: signing in is confirmed once, being
signed in is confirmed all the time.

Read strictly, redeeming the code over the internal address already is idp's
confirmation. The announcement is a second look, not a second lock of equal worth: both
come from the same machine. It is demanded all the same, for two reasons. It catches the one
careless place in a service. And a session can only begin while the channel that can end
it is working.

## The flow

```mermaid
sequenceDiagram
    autonumber
    participant B as Browser
    participant S as Service (idp-kit)
    participant I as idp
    Note over S,I: a long poll is always open:<br/>S asks, I answers when there is something
    B->>S: sign in
    S->>S: store attempt: nonce, state, PKCE verifier,<br/>hash of a cookie for this browser (15 min)
    S->>I: pushed request, signed with the service's key
    I-->>S: request_uri (90 s, for one browser)
    S-->>B: cookie, redirect to idp
    B->>I: open request_uri, sign in (or already signed in)
    I->>I: one transaction: service session "offered",<br/>code (60 s, once), announcement into the outbox
    par second leg
        I-->>S: poll answer: session-established<br/>{txn = nonce, sid, sub, acr}
        S->>S: check it, store "announced", acknowledge
    and first leg
        I-->>B: redirect with code, state, iss
        B->>S: callback
    end
    S->>S: state and cookie belong to an attempt?
    S->>I: code + PKCE verifier + key
    I->>I: code used, service session "live"
    I-->>S: ID token {nonce, sid, sub, acr}
    S->>S: check it. Announcement for this nonce there?<br/>else wait up to 5 s
    S->>S: same sid, same sub, same acr: one transaction<br/>"announced" → "live", session row, attempt gone
    S-->>B: the service's own session cookie
```

The announcement is an ordinary Security Event Token, here for postgate, the author's inbox
for reports. `txn` is the claim RFC 8417
has for tying things together; we put the attempt's `nonce` in it. The browser
never sees the nonce, since the request was pushed.

```json
{
  "iss": "https://id.example.org",
  "aud": "postgate",
  "iat": 1766570000,
  "jti": "0197f0…",
  "txn": "<nonce of the attempt>",
  "sub_id": {
    "format": "complex",
    "user": { "format": "iss_sub", "iss": "https://id.example.org", "sub": "0197…" },
    "session": { "format": "opaque", "id": "<sid>" }
  },
  "events": {
    "https://schemas.openid.net/secevent/caep/event-type/session-established": {
      "event_timestamp": 1766570000, "acr": "phr", "amr": ["swk", "user"]
    }
  }
}
```

Header `typ: secevent+jwt`, no `exp`, signed with the **events key**, which is
not the key for ID tokens and is published in another key set. An event can
therefore never pass as an ID token or the other way round.

### The rule, as states

The kit keeps one entry per `sid`, in a text that the service stores (one row, replaced only
by whoever has read it last). Taking turns at this text makes the order irrelevant:

```mermaid
stateDiagram-v2
    [*] --> announced: session-established
    announced --> live: callback with matching token
    announced --> ended: 2 min without callback, or revoked
    [*] --> ended: revoked before it was announced
    live --> ended: revoked, signed out, expired
    ended --> [*]: removed after a day
```

`ended` is final. "Revoked" and "callback" cannot pass each other: whoever comes second
finds the text changed, reads it again and sees what the first did.

| What happens | What the service does |
|---|---|
| Browser before the announcement (rare: the poll was just reconnecting) | the callback wakes the poller at once and waits up to 5 s |
| No announcement after 5 s | no session. "The identity service has not confirmed this sign-in. Try again." Logged as a warning, since it means a broken channel or an attack |
| Announcement, but nobody comes back | ends after 2 min; idp ends its side with the code after 60 s |
| Announcement does not match (`sid`, `sub`, `acr`) | refused, attempt deleted, alarm in the log, the session is ended at idp |
| Announcement without an attempt of ours | stored and left to expire; it opens nothing |
| The same event twice | its number is not the next one: acknowledged, nothing happens |
| Callback opened twice, "back" button | the attempt is gone; if the browser already has a session, go on, else start again |
| Two tabs | two attempts, each with its own cookie name |
| Signing in again for a sensitive action, but as somebody else | the attempt names the expected `sub`. Another one changes nothing at the old session: "You are signed in as Ada. Sign in as Ada, or sign out first." |
| Password changed while a sign-in is under way | idp drops open attempts, codes and offered sessions of the account in the same transaction; redeeming fails |
| Service restarts between redeeming and storing | the person clicks again. The orphan ends at the daily comparison |

### The stream

Standard Shared Signals with **poll** delivery (RFC 8936): the service asks with
a long poll, idp answers as soon as there is something. Polling instead of push,
because then the service opens the connection: no open door at the service, no
address idp has to trust, works from behind a router, and a silent failure is
noticed at the side that must act.

- One stream per service. It begins with the first comparison; what never asks leaves no pile.
  The service proves itself with a 10-minute token it gets for its key.
- What happens to a session is written by the transaction that causes it. What happens to an
  account comes out of a comparison, made when the service asks: what it was told last with
  what is true now. That covers what no single change causes, such as a role that ends by its
  date, and loses nothing either.
- idp writes events into an outbox in the transaction that makes the change.
  Nothing is lost by a crash, nothing is announced that did not happen.
- An event stays until it is acknowledged. The service acknowledges after its
  own commit, in the next poll.
- **Events of a stream are numbered without gaps**, when the service asks and in the order in which
  they were written, and every answer names, in a
  header, the last number and idp's `epoch`. The service applies them strictly in this
  order, one process at a time (a lock in its database), and remembers the last one. RFC 8936
  leaves the order open, but a late "enabled" must not undo a newer "disabled". And if
  somebody with a stolen key fetches and acknowledges events, the service sees the missing
  numbers at its next poll: not fresh, compare.
- **`epoch`** is the time at which this idp was set up, restored or promoted. The answers
  of stream and token endpoint and the policy bundle carry it. A service takes
  nothing with a lower one than it has seen; a higher one means: compare.
- An event the service cannot read (signature, form) is reported back (`setErrs`) and makes
  the channel "not fresh". A comparison follows at once and makes it fresh again.
- An event it can read but not store, for example a name its database refuses, is
  acknowledged, logged and shown in *Health*; the old copy stays. One odd account must not
  close the service for everybody. Events that end something touch only columns that
  cannot refuse. An unknown event type is acknowledged and ignored.

| Event | Service does |
|---|---|
| CAEP `session-established` | see above |
| CAEP `session-revoked`, one session | ends that `sid` |
| RISC `account-disabled`, `account-enabled` | locks or unlocks the local account: sessions, API keys and open streams end. Said as well when somebody may not use this service any more: for the service both are the same |
| RISC `account-purged` | locks it, forgets name and address, and [clears up after it](programs.md#gone-for-good); what is left of it there is for the service to say |
| CAEP `token-claims-change` | new name, address, username |
| SSF `verification` | proof that the channel works from end to end; once an hour |

Rights come on a way of their own, a question that waits ([permissions](permissions.md#where-it-is-decided)). A changed
password is no event: the sessions it ends are.

Open connections of a service (WebSocket, event stream) end with their session.
The kit offers a "session ended" signal for this, because several services never
look again once a stream is open.

## When the channel is down

A poll that returned everything there was proves that the service knew all up to
the moment it asked. That moment, by the service's own clock, is `fresh_at`. No
clocks are compared between machines.

| Age of `fresh_at` | New sign-ins through idp | Normal actions | Sensitive actions |
|---|---|---|---|
| up to 1 min | yes | yes | yes |
| up to 15 min | no (idp is away anyway) | yes | yes |
| up to 24 h | no | yes, with a note in the page | **no**: "The identity service cannot be reached; this action needs it." |
| older | no | **no**, sessions are kept but rest | no |

They rest instead of ending, so nobody has to sign in again when idp comes back.
API keys and agents' connections that a service has issued to an account kept by idp follow
the same table.
A service sets its own limits below the tenant's. What is sensitive says the
manifest; without one, it is everything an admin does.

The price is plain: somebody suspended while a service is cut off keeps normal
access there for up to 24 hours. An admin of the service can end the session on
the spot. An accidental outage is far more likely than an attacker who cuts one
service off, therefore the long limit.

**A program removed at idp is cut off, too**, and cannot be told: nobody new gets in, but its sessions go on by this
table for up to a day. To end them now, first take away who may use it, which ends them within seconds, and remove it then.

### After a gap

After more than an hour without contact, after a start with an older database,
with a missing number, with a new `epoch` and once a day, the service compares
([on the wire](../specs/002-confirmed-sign-in/contracts/http.md)). It sends the list of its sessions and accounts. idp answers with a picture **as of event number
N**: the service's sessions, offered and live, and for every connected account its state,
name, address and username. The service takes it over in one transaction and goes on with N + 1.

| In the comparison | Then |
|---|---|
| a session announced up to number N, or in an earlier `epoch`, is not in the picture | the service ends it |
| a session announced later | left alone: its sign-in is still under way |
| an account is suspended, renamed, active again | as the event would have done. So a lost "account disabled" is made good, too, and API keys stop |
| an account that idp has deleted for good, however long ago | the service [clears up after it](programs.md#gone-for-good). So an old backup of a service brings nobody back |
| an account idp does not know | locked, and reported to the service's admin. Nothing is deleted: an idp that was put back to an older state says the same |
| idp has a session the service does not know | idp ends it, if it was redeemed more than 5 min ago |

A stream unread for 30 days is closed; then the comparison is the only way back in.

### If only one leg works

Token endpoint reachable, stream not: no sign-in. There is deliberately no
switch "accept without confirmation" at runtime. It would be used in the first
outage and stay. A service that does not want the second leg is configured
without it and behaves like finished software.

## Revoking, end to end

```mermaid
sequenceDiagram
    participant U as You, at idp
    participant I as idp
    participant K as KataLab
    participant P as postgate
    U->>I: "This was not me": end all sessions
    I->>I: one transaction: sessions ended,<br/>events in the outbox, audit entry
    par
        I-->>K: poll answer: session-revoked
        K->>K: rows "ended", WebSockets closed
        K->>I: acknowledged
    and
        I-->>P: poll answer: session-revoked
        P->>I: acknowledged
    end
    I-->>U: KataLab: done. postgate: done. Field Notes: not reached since 14:02
```

The page shows per service whether it has confirmed. "Done" means the service
said so, not that idp sent something.
