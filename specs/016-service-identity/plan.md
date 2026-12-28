# Plan: Service identity

**Date**: 2026-12-28 | **Spec**: [spec.md](spec.md) | **State**: draft. It rests on the recommendations for [S1 to S4](spec.md#decisions-that-are-jeans), which are open. Nothing is built

## Summary

Almost everything is there: programs with a key of their own, roles, the bundle that arrives within two seconds, the weighing. New are one table, one more kind of holder of a role, one more format of the bundle, and in the kit
a signature on one side and its check on the other. **No new endpoint, and idp is not asked when programs speak with each other.**

```mermaid
sequenceDiagram
    participant A as Ada
    participant I as idp
    participant F as Field Notes
    participant D as Digest
    A->>I: Digest is Reader in Field Notes
    I-->>F: bundle: digest, its public key, reader
    Note over D: signs with its own key:<br/>I am digest, for field-notes, now
    D->>F: GET /pages, Authorization: Bearer (proof)
    F->>F: key of digest fits? for me? fresh? first time?<br/>then: does Reader contain page.read?
    F-->>D: the pages
    Note over I: is not asked, and may be away
```

| Repository | What |
|---|---|
| idp | a program as holder of a role; format 3 of the bundle; pages |
| idp-kit, Go and Rust | signs a proof; checks one; says who came |
| starter template | an example of each side |

## How a program proves itself

| | Works while idp is away | idp has to | Somebody can steal | Fits |
|---|---|---|---|---|
| **A proof that the program signs itself** (taken) | yes, as long as the rights are fresh | nothing: the public key travels in the bundle | one proof: a minute, one program, once | "decisions are made where the data is"; the kit signs like this already, towards idp |
| A token from idp, `client_credentials` with `resource` (RFC 8707), its hash in the bundle | an hour, then no more | issue one an hour for each pair, store it, ring | the token: an hour, one program | plain OAuth, and the target would hardly change. But idp becomes part of every nightly run |
| The same, signed by idp (RFC 9068) | an hour | have one more signing key, which opens every program | the token; or that key, and with it everything | T3 has no such key on purpose |
| TLS certificates on both sides (RFC 8705) | yes | issue and replace certificates | nothing on the way | ends at the first reverse proxy, which would have to tell who came. That is T22 |
| A key as today | yes | nothing | the key: everywhere, until somebody notices | what we want to get rid of |

**It is no invention.** It is the JWT with which a program proves itself to idp (`private_key_jwt`, RFC 7523), made out for another reader. Google lets service accounts call its interfaces with one that they sign themselves,
without asking for a token before ([AIP-4111](https://google.aip.dev/auth/4111)); it lasts an hour there. The IETF is writing down the same for programs among themselves, as
[*Workload Proof Token*](https://datatracker.ietf.org/doc/draft-ietf-wimse-wpt/) (WIMSE, draft 02 of August 2026): `aud`, `exp`, `jti`, seconds to minutes. It wants a second token beside it that says which key belongs to
whom. The bundle says that here. When the draft is a standard, its form can replace ours in a new kit; until then it is a draft that has just changed its header.

**Not bound to the request.** A proof does not say which call it is for. DPoP (RFC 9449) names method and address, but for an MCP server every call is `POST /mcp`, and what is asked stands in the body. Whoever sits in
between and can take the proof can change the body as well. Signing the body (RFC 9421) would close that, and costs both sides an exact agreement about bytes that proxies change. TLS up to the program does the same.

### The proof

```http
POST /mcp HTTP/1.1
Host: notes.example.org
Authorization: Bearer eyJ…
```

| Part | | |
|---|---|---|
| `typ` in the header | `idp-program+jwt` | an ID token, an event, a DPoP proof or an assertion is none (RFC 8725, 3.11) |
| `alg` | `ES256` | the only one. The kit takes it from the key and not from the header |
| `iss`, `sub` | `digest` | the id of the program that asks; both the same |
| `aud` | `https://id.example.org/programs/field-notes` | one text, no list: the issuer, `/programs/`, the id of the program that is asked |
| `iat`, `exp` | now, and 60 s later | more than 60 s apart: refused |
| `jti` | 32 random bytes | counts once |

There is nothing at this address; it is a name. It contains the issuer, so the same id at another idp is another name, and it can never be the issuer itself, which is what idp demands as the only audience of an assertion
([RFC 10070](https://www.rfc-editor.org/rfc/rfc10070.html), section 4; idp has compared like this since 1.0.0).

### In the bundle, format 3

With `reads=3`. With less: as before, byte for byte. New in it:

```json
"audience": "https://id.example.org/programs/field-notes",
"programs": {
  "digest": {
    "name": "Digest",
    "keys": [{ "crv": "P-256", "kty": "EC", "x": "…", "y": "…" }],
    "roles": [{ "id": "g7", "role": "reader" }]
  }
}
```

- `roles` has the form of `people`: with `until` if there is an end, and with `on` once there are things (cut C of 004).
- Only programs that have a role here which counts now, and a key on P-256. No key, no entry.
- `rules` with `"who": "keys"` hold for programs as well, and so do those for `"everybody"`.
- A new question can say `programs_used=digest`, beside `used=` for keys: when a role was last used, for the page.
- What idp compares to see whether there is something new is the text of the lowest format that says everything: with no program in it, nothing seems new to anybody.
- The trap of format 2 is there again: whoever holds a lower format than it reads asks [without `have`](../006-machines-and-agents/contracts/http.md#what-the-kit-does).

### What the kit of the one that answers does

1. `Authorization: Bearer`, three parts, `typ` is ours. Else it is not for this: a key of idp, or something of the program's own.
2. Find `iss` in `programs`. Not there: fetch the bundle once, at once, as for an unknown key, **once a second at most for all together**; then no.
3. The signature fits one of the `keys`. None: like 2, for the program may have been connected anew a moment ago.
4. `sub` is `iss`; `aud` is `audience`, letter by letter; `exp` at most 60 s after `iat`. Clocks may be 60 s apart, as everywhere.
5. `jti` was not there yet. Remembered in memory until the proof is over in any case, and only now: whoever has no role cannot fill the memory.
6. Ask the rights for the program. Too old for this level: *away*.

Answers as for keys: 401, 403, and 503 if only idp could say.

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| Which identity? | the program that is there, `clients` | a "service account" beside it would be a second name for the same thing, with a page and an end of its own |
| The same key as towards idp? | **yes** | two keys would lie in the same place and be stolen together. That neither side takes what was meant for the other is up to `typ` and `aud`, in both directions, with a test each (T62) |
| Where is the role stored? | **a table of its own, `program_grants`** | a row in `grants` without account and group *means everybody*, in the code and in `may_use`. The version before still runs on the new tables ([deployment](../../docu/deployment.md#a-new-version)): it would read a role for a program as one for everybody. Of a table that it does not know it takes nothing |
| Does a new key count the state of rights up? | no, it only rings | as for keys of agents (M17): it would refuse the change that somebody is weighing |
| Roles for everyone? | no | [spec](spec.md#three-who-ask) |
| Rules for programs alone? | no: *keys and agents* becomes *keys, agents and programs* | what has no person in front of it. A new word in the closed form would be one that every kit has to learn, and nobody has asked for it |
| While a program only compares (`compare`)? | idp decides about programs all the same | the program has no role of its own for them, so there is nothing to compare, and still only one source (T44). With `own`, no program gets in |
| When does a kit ask for format 3? | when the program that uses it has said that it takes programs in | a new kit in an old program must not make idp offer something that nobody there understands (FR-1601, US1.7) |
| Who gets the answer "who may do this?" | people only, as today | it is for mails and for "who can help" |
| Remembering what was used, in several copies of a program? | each for itself | a common store for a minute is more than it is worth; what remains stands in T61 |

## Parts

**idp**

| | |
|---|---|
| `idp-rights` | `programs` beside `people`; whoever asks is a person, a key or a program; the steps *let in*, *in person*, *has*, *rules*, *proof* for the third. Cases first (`cases/rights.json`), then the comparison with Cedar |
| `permission/grant.rs`, `state.rs` | `Holder::Program`; refuses itself, one without a key, and a program that does not read format 3 |
| `permission/weigh.rs`, `explain.rs` | whoever gains is a person or a program. For a program all networks are tried and no way of signing in |
| `permission/bundle.rs` | format 3 |
| Migration (next free number when it is built) | `program_grants`: like `grants`, with `program_id` in place of account and group; foreign keys to both programs, `ON DELETE CASCADE`; row level security; `rights_changed`. A change in `client_secrets` rings if the program has a role somewhere |
| `restore.rs` | `role.take` and `role.give` for the new table (FR-1616); the table is in the backup |
| `sign.rs`, `read_assertion` | refuses the `typ` of a proof. Today it does not look at `typ` at all; the audience alone keeps the two apart. One without `typ` stays good, as RFC 10070 wants it |
| `proto/idp/v1/rights.proto` | `Holder.program_id`; in the list of programs, whether one can be given a role, and why not |
| Pages | *Give a role*: programs under *Who*, the two sentences in the effect. Program: *What it may do elsewhere*, and a program among *Who*. The map: a line *Programs* as soon as one has a role. *Why not?*, rules, log, *Connect anew*. New pictures |

**idp-kit**, both languages, by the same cases. All of it stands beside what is there, so that nobody has to change anything:

| | |
|---|---|
| The one that asks | `idp.proof_for("field-notes")` / `Idp.ProofFor`: the text for the header, a new one for each call, also for a call that is repeated. Refuses with a reason: not connected, connected with a password, taken for a copy |
| The one that answers | a setting *takes programs in*; `guard.caller(header)` / `Guard.Caller`: nobody, a machine (as today) or a **program** with id and name; `guard.check_program(…)`, and `by()` for the log. The function of today, `machine`, does not know proofs and says "no key of idp" |
| Reading | format 3, refused as a whole if anything in it is unknown |
| Test idp | gives roles to programs, takes them away, connects anew |
| Cases | a new file `cases/programs.json`: each part of the proof missing, spoiled, too long, for somebody else; twice; another key; clocks; without idp for 1, 16 and 1441 minutes |
| `docu/use.md` | both sides, and the sentence about [whose data](spec.md#what-the-program-that-answers-has-to-decide-itself) |

To look at while building: whether a new field in the public types of `idp-rights` breaks somebody who builds them by hand. The kit promises its public API since 1.0.0.

**Template**: the setting for a program that is asked (address, id at idp), one call as an example; on the other side one address that takes a program in.

## Order

1. Cases, `idp-rights`, both kits: they can read and check before anybody sends anything.
2. idp: table, format, pages.
3. Template, `docu/` (permissions, pairing, agents, programs, threat model, design), the contract from this page into `contracts/http.md`.
4. The first pair, with the old key beside it for a week.

Notifications are being built in idp at the same time (`015`, with a migration of its own). The number of the migration is taken when this one is built; the two meet in `specs/README.md` and in the navigation at most.

## Threats

New rows in the [threat model](../../docu/threat-model.md#services-outposts-tenants), marked as phase 16:

| # | Threat | Answer | Remains |
|---|---|---|---|
| T61 | **A proof is taken on the way** and shown again | 60 s, one program, once; TLS up to the program | whoever ends TLS in between can use one in place of the program instead of passing it on. Several copies of a program, and one that has just started, do not know what another one has seen: once each, within two minutes |
| T62 | **A proof for one is used at another**, above all at idp: a program gets another to sign for somebody else's name (*audience injection*, RFC 10070) | the kit builds the audience from the issuer and the id in its own settings, never from an answer; idp takes its issuer as the only audience and refuses our `typ`; programs take no assertion | an administrator who enters a wrong id |
| T63 | **A program is broken into** and uses its roles elsewhere | only what was given by name; no roles for everyone; what manages needs a touch; the page of the program lists everything it may do elsewhere; removed or connected anew, it is out within 2 s | what its roles contain, until somebody notices; where a program is cut off from idp, up to 24 h (T21) |
| T64 | **Through one program into the other**: Bob may not read Field Notes, but he may use Digest, which reads it | the page says so before the role is given; a role that contains little | Digest decides whom it shows what it has fetched. idp cannot know |
| T65 | **The identity changes hands**: a stolen line for *Connect anew*, a wrong yes to a program that asks with a known address, a copy of the database | the line works once, for an hour, after a touch; both pages name the roles that come along; a copy notices that it is one and signs nothing; the real program is refused and says so | whoever has the private key and wants to: T6 |

Touched as well: T6 and T17 (a stolen key opens more than before, if the program has roles elsewhere), T21, T23, T36 and T49 (restore), T40 (programs are weighed), T42, T44, T45 and T47 (what *Connect anew* brings along). The sentence "connected opens
nothing" in [pairing](../../docu/pairing.md) gets an exception.

## Constitution Check

| Principle | Result |
|---|---|
| I simple | one table, no module, no job, no endpoint, no dependency: both kits sign and check ES256 already |
| II core | the holder is part of the same aggregate; the rule stands once, in `idp-rights` |
| III contract | administrators over Connect; the bundle keeps its endpoint |
| IV trust | idp calls nobody; a program believes the bundle and nothing that the other side says about itself |
| V real tests | cases for both languages; a pair of real programs over HTTP; stories through the contract |
| VI versions | nothing new |
| VII fails closed | unknown is a no; an older idp and an older kit give nobody anything; JWT as written, with rules of ours on top |

## If a decision is changed

| | Then |
|---|---|
| S1, no supplement | nothing of this is built. Keys without an end go on; worth doing then: a key that is not ended by a new password of its owner |
| S2, a token from idp | *The proof* goes, `programs` carries hashes instead of keys. idp gets a scope with `resource`, a table of tokens, and asks to be there every hour. Asking gets simpler for software without the kit |
| S3, never manage | one line in `idp-rights` and a case; the page leaves such actions out and says so. No touch is needed then |
| S4, roles rest after *Connect anew* | a state at `program_grants`, a line in *Worth a look*, a button with a touch; the pair stands still until then |

## Not verified

- How long signing and checking take. ES256 is fast enough for the sign-ins of today; it will be measured for a program that makes many calls.
- Whether common MCP libraries let a program set a new header for each call, and not only once for a session. If one does not, that side needs its own HTTP client.
- That the two sentences of the effect are understood. To be looked at with the first pair.
