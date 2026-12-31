# Design

What idp is, how its parts fit and why they are cut this way. This page is the
entry; each part has a page of its own.

| Page | Answers |
|---|---|
| [threat-model](threat-model.md) | who attacks what, what stops it, what remains |
| [accounts](accounts.md) | tenants, accounts, sign-in, recovery, sessions, audit |
| [confirmed-sign-in](confirmed-sign-in.md) | protocols, and the second channel that confirms every sign-in |
| [permissions](permissions.md) | manifest, roles, rules, the pages, where a decision is made |
| [permissions-research](permissions-research.md) | how AWS and others do it, where it hurts, and our answer |
| [agents](agents.md) | keys for scripts and agents: how to use them, and what a program with an MCP server does |
| [services](services.md) | the counterpart in the template (the author's own starter project for new services, not public), passwords typed in a service, moving existing accounts |
| [outposts](outposts.md) | forward auth, read caches; why no ledger |
| [instances](instances.md) | a second idp that takes over; why not two that write |
| [operations](operations.md) | start without circles, emergency access, backup, keys |
| [deployment](deployment.md) | setting it up, a new version, fetching backups, restoring, step by step |
| [sources](sources.md) | the standards and libraries relied on, with versions |
| [review](review.md) | what an attacker's review found, and what became of it |
| [../specs](../specs/README.md) | the phases, each with requirements and acceptance |

Status: designed 2026-12-24. Built in 1.0.0: phases 001 to 006 and 009 to 014. Built
in 1.2.0: 015 (notifications) and 016 (programs that act for themselves); in
1.3.0: 017 (settings of programs in one place); in 1.4.0: 018 (open deletions); in 1.5.0: 019 (devices of programs) and 020 (one mail for several changes).
Not built: 007 (tenants for others) and 008 (SAML, more providers). What was built and
never tried outside of tests: [not tried yet](../specs/README.md#not-tried-yet).

## In one paragraph

idp keeps the accounts of a tenant in one place: password, passkeys, second
factor, Google. Services let it sign people in, through OpenID Connect like any
other provider. Services made with idp-kit get more: a sign-in counts for them only
when idp has also confirmed it over a second channel that the service itself
opened, and the same channel ends sessions within seconds. A service can
publish which actions and resources it has, and idp then says who may do what,
by role or by policy. Apps without a login of their own stand behind an
outpost. Every service keeps working with accounts of its own when no idp is
configured, and an account that already exists in a service can move over and
back without its data moving at all.

## The parts

```mermaid
flowchart LR
    B[Browser]
    subgraph primary["idp serve (the only writer)"]
        ACC[accounts<br/>factors, sessions]
        OP[OpenID provider]
        EV[event streams]
        PERM[permissions<br/>manifests, policies]
        AUD[audit]
    end
    DB[(PostgreSQL)]
    SBY[(second instance<br/>has everything, takes over)]
    subgraph own["own service"]
        KIT[idp-kit]
        SDB[(its database:<br/>session, last events,<br/>policy bundle)]
    end
    subgraph edge["machine that ends TLS"]
        NG[reverse proxy] --> OUT[idp outpost]
    end
    APP[app without login]
    TP[finished software<br/>with OpenID Connect]
    G[Google]

    B -- signs in --> OP
    ACC -. upstream .-> G
    primary --> DB -. every change .-> SBY
    B --> own
    KIT -- "1 code, 2 events, 3 bundle<br/>(the service always calls)" --> primary
    KIT --- SDB
    B --> NG --> APP
    OUT -- same as a service --> primary
    TP -- plain OpenID Connect --> OP
```

One binary with two roles: `idp serve` and `idp outpost`. One PostgreSQL. A
library, `idp-kit`, for services in Go and in Rust.

## The ideas that carry it

1. **One writer.** Accounts, sessions and policies change in one place only.
   Everything else holds copies that say how old they are. No merging, no
   conflicts, no fork of a user's history ([outposts](outposts.md), [instances](instances.md)).
2. **The service's own account stays.** A service keeps its account row, its id
   and every foreign key. idp adds one link, issuer and subject. This makes
   moving in, moving out and running without idp the same small step
   ([services](services.md)).
3. **Two legs for every sign-in.** What the browser brings and what the second
   channel says must agree, and that channel does not pass any proxy. A forged token, a
   stolen signing key or a stolen code is not enough alone, and nobody is signed in unless the
   channel that can sign them out works ([confirmed-sign-in](confirmed-sign-in.md)).
4. **The service always dials.** Events, bundles and codes are fetched by the
   service. No service needs an open door for idp, and idp needs no list of
   addresses it may call.
5. **Decisions are made where the data is.** The service evaluates a
   copy of the rights, because only it knows the resource. Its answer costs no
   network call and survives an outage ([permissions](permissions.md)).
6. **Fresh or honest.** Every copy knows when it last was complete. Older than
   allowed means "no", not "probably".
7. **Standards on the wire.** Where a finished standard does the job, idp uses
   it unchanged and adds rules only to its own side. Nothing here is a new
   cryptographic construction.
8. **An e-mail address suggests, it never proves.** No account is found, linked
   or merged because two addresses are equal.

## What is standard and what is ours

| Need | Taken from | Ours |
|---|---|---|
| Sign-in | OpenID Connect; OAuth 2.1 (draft 16) with the rules of RFC 9700 | own services use the strict form: pushed requests, key instead of client secret, 60-second codes, as in FAPI 2.0 |
| Confirmation and revocation | Shared Signals Framework 1.0, CAEP 1.0, RISC 1.0, delivery by polling (RFC 8936) | the rule "no session without both"; numbers and `epoch` of the stream; freshness; the comparison after a gap |
| Password typed in a service | the challenge endpoint of *OAuth 2.0 for First-Party Applications* (draft 04) | who may use it; and that a web service uses it at all, which the draft advises against |
| Passkeys | WebAuthn, library `webauthn-rs` | nothing |
| Rights | nothing (the plan until 2026-12-25 was Cedar: [why not](permissions-research.md#cedar-weighed-again)) | the manifest, roles, rules from a closed list, "an error is a no"; [decided](permissions.md#decisions-that-are-jeans) |
| Asking from outside | AuthZEN Authorization API 1.0 | nothing |
| SAML | SAML 2.0, provider side only | nothing (last phase, on demand) |

## Numbers

One place for them; the other pages refer to it.

| What | Value | Why |
|---|---|---|
| Pushed request until it is opened | 90 s | it is opened by a redirect at once; from then on it belongs to that browser and yields one code |
| Sign-in page until it is done | 15 min | finding the phone takes a while |
| Authorization code | 60 s, once | FAPI 2.0 allows no more |
| ID token | 2 min | read once, by the callback |
| Service waits for the confirmation | 5 s | normally it is there before the browser |
| Access token for idp's own API | 10 min, opaque | revocable, no key to steal |
| Session at idp | 30 days, 14 days unused | as in the template. What an open page asks by itself is no use |
| [Step-up](accounts.md#step-up-once-more-for-what-matters): administration, changes of factors, sensitive actions of services | sign-in no older than 15 min, with the strongest factor | a stolen cookie must not be enough |
| Giving rights, resetting factors, adding services, their keys or redirect addresses | a touch of the passkey each time | a program in a signed-in browser must not be enough |
| [Key of an agent or a script](accounts.md#machines-and-agents) | 90 days to begin with, any day or no end if its owner chooses that | one that runs out unnoticed stops programs |
| Connection of an app | a year at most, 90 days to begin with | nobody remembers it after that |
| Connected app: secret for the program, question that waits for a yes, code | 1 h, 15 min, 60 s | as short as people and programs can stand |
| Old secret after a new one | a day for a key, 30 s for an app | nothing stands still while it is replaced |
| New tokens of a connected app, and calls for more of any key | 60 and 30 an hour | enough for several processes; what runs wild stops, and loses nothing |
| Session at a service | 30 days at most, the service may be stricter | |
| Long poll | 25 s | below every proxy's default |
| Revocation reaches a connected service | 2 s (99 of 100) | measured from commit to commit |
| Data may be old, normal actions | 24 h ([decision](#decisions-that-are-jeans)) | outage of idp overnight must not close everything |
| Data may be old, sensitive actions | 15 min | |
| Undelivered events are kept | 30 days, then a full comparison | |
| [Notifications](notifications.md) in the list | 90 days | the log goes further back |
| Mails about changes in an account wait | until nothing more has changed for 3 min (0 to 10, set by an administrator), 15 min at most | several changes are one mail, and nobody can hold up a warning ([mail](mail.md#several-changes-one-mail)) |
| Turn of the process that sends mails | 1 min, anew with each mail | longer than a mail takes, short enough for a code |
| Copy of the audit log off the machine | every minute | a restore must know what was ended after the backup |
| New signing key | every 90 days, published 7 days before use | |
| New password | at least 15 characters | NIST 800-63B-4 for passwords that stand alone |

## Why build it

There are finished products, authentik for one. What they do not have
together is the confirmation over a second channel, permissions described by
each service, and a way to move the existing accounts without breaking a
foreign key. The price is honest work on security code that nobody else checks.
Three things limit it:

- Services speak OpenID Connect. If idp disappoints, another provider can take
  its place; the second channel is switched off by configuration then.
- Protocol, passkeys and signatures come from maintained
  libraries and are checked with foreign tests (the OpenID conformance suite). The
  evaluation of rights is small and compared with Cedar.
- Every service keeps the way back to accounts of its own.

## Phases

Each one is useful if the next never comes.

```mermaid
flowchart LR
    P1[001 accounts<br/>and OpenID Connect] --> P9[009 signing up<br/>and idp-kit]
    P9 --> P2[002 confirmed<br/>sign-in]
    P2 --> P3[003 accounts<br/>from services]
    P9 --> P4[004 permissions]
    P2 --> P13[013 two<br/>instances]
    P2 --> P5[005 outposts]
    P4 --> P6[006 machines<br/>and agents]
    P1 --> P7[007 tenants<br/>for others]
    P1 --> P8[008 SAML and<br/>more providers]
```

| Phase | Useful alone because |
|---|---|
| [001](../specs/001-accounts-and-oidc/spec.md) | Gitea, Nextcloud, Proxmox and the like sign in with one account |
| [009](../specs/009-sign-up-and-kit/spec.md) | one sign-up opens every service made from the template, and a new one is connected by settings |
| [002](../specs/002-confirmed-sign-in/spec.md) | the first own service signs in through idp, and "end all sessions" works there in seconds |
| [003](../specs/003-accounts-from-services/spec.md) | people keep typing e-mail and password where they always did, with one password for all |
| [004](../specs/004-permissions/spec.md) | rights are given in one place and "why not?" has an answer |
| [013](../specs/013-instances/spec.md) | work on a machine, or its end, no longer stops signing in |
| [005](../specs/005-outposts/spec.md) | apps without a login of their own are protected, too |
| [006](../specs/006-machines-and-agents/spec.md) | keys of agents and scripts end with their owner |
| [007](../specs/007-tenants/spec.md) | somebody else can run their accounts here |
| [008](../specs/008-saml-and-providers/spec.md) | only if an app needs it |

## Left out on purpose

| Left out | Reason |
|---|---|
| Signing in at an outpost while idp is away | it would need everybody's password hashes at the edge |
| A ledger per user, several writers | [outposts](outposts.md#why-not-a-ledger-per-user), [instances](instances.md#1-both-write-versions-decide): costs much, and does not solve revocation while cut off |
| One person as a member of several tenants | somebody would have to own the password; federation does it instead ([accounts](accounts.md#tenants)) |
| Codes by SMS or e-mail as second factor | NIST rules e-mail out, SMS is weak and costs money |
| Codes of the app typed in a service | with password and code a compromised service could sign in at idp itself |
| "Sign in as this user" for admins | too easy to misuse; the explain page shows what somebody may do |
| Sharing on the level of single documents (Zanzibar style) | that is the service's own data, not a central right |
| LDAP, SCIM, a builder for sign-in flows, risk scores | nobody here needs them |
| Encrypted ID tokens, implicit and hybrid flow, password grant | obsolete or forbidden by RFC 9700 |

*Later*, if there is a need: session cookies bound to the device (DBSC, in
Chrome for Windows since 2026), Google's own security events, account commands
to services once *OpenID Provider Commands* is final, deletion "everywhere".

## Decisions that are Jean's

Jean is the author. All four decided on 2026-12-24.

| # | Question | Decision | Hard to change later? |
|---|---|---|---|
| D1 | Under which address does it live? | the address is fixed before the first passkey is made, a name of its own like `id.example.org` | **yes**: issuer and passkeys are bound to it |
| D2 | Where does it run? | in a container beside others, or on a machine of its own. Beside others, whoever gets the machine through one of them has idp as well. New versions are installed by hand, not by themselves | no |
| D3 | May services take the central password? | yes, per service, but only for accounts without passkey, app or admin rights. A broken-into service then gets the password of whoever types it there | no |
| D4 | How long may services go on while idp is away? | 24 h for normal use, 15 min for sensitive actions. Added by Jean: for something critical one proves again who one is, with the password or a second factor ([step-up](accounts.md#step-up-once-more-for-what-matters)) | no |

Everything else on these pages is decided unless Jean objects. The
[constitution](../.specify/memory/constitution.md) got the additions this
design needs (version 1.1.0). Five more decisions, about [permissions](permissions.md#decisions-that-are-jeans),
followed on 2026-12-25 (version 1.2.0), seven about [pairing](pairing.md#decisions-that-are-jeans) on 2026-12-26 (version 1.2.1), and four about
[programs that act for themselves](../specs/016-service-identity/spec.md#decisions-that-are-jeans) on 2026-12-28.
