# Implementation Plan: Pairing

**Date**: 2026-12-26 | **Spec**: [spec.md](spec.md) | **State**: [K1 to K7](../../docu/pairing.md#decisions-that-are-jeans) are decided as recommended, and
this plan rests on them ([what hangs on each](#if-a-decision-is-changed)). Built in 1.0.0, but for the recipes.

## Summary

idp learns to add a program that registers itself (RFC 7591), with a pairing key that works once. Most of it exists: programs with a key of their own, the internal address with its CA, the touch for one act, manifests and
roles. New are one table, two endpoints, a few calls and pages. The larger half is in the kit, which today knows only a secret.

```mermaid
flowchart LR
    subgraph kit [idp-kit 0.3]
        L[line] --> C[connection:<br/>key pair, CA, store]
        C --> PV[provider:<br/>pushes requests,<br/>signs instead of a secret]
        C --> G[guard:<br/>the same]
    end
    subgraph idp
        E["/oauth/register, /ca<br/>internal address"] --> CO[core: provider<br/>pairing.rs, connect.rs]
        RPC[PairingService] --> CO
        CO --> DB[(pairings,<br/>clients)]
    end
    C --> E
    W[pages: the line,<br/>is connected, who may?] --> RPC
    TPL[template:<br/>one setting, one page] --> kit
```

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| A module of its own? | no, two files in `provider` | what comes out is a `Client`, in one transaction with the used key. Two modules would need a port between them only to share it |
| Manifest within the registration? | **no.** The kit sends it a moment later, as at every start | the first idea was to bring it along. But the endpoint exists, roles are chosen after connecting anyway, and a stranger can send 8 kB instead of 256 |
| Own endpoint or RFC 7591? | RFC 7591 | the form is a standard's, so the constitution (III) stays as it is. 202 for those who wait is ours; the RFC knows no waiting |
| Managing it by RFC 7592? | no | it needs a second lasting secret. Whoever is known by their key gets the same answer again, and that is all a program needs |
| How does it prove its key? | DPoP proof on this one request | a finished form for exactly this. `private_key_jwt` names a client id, which it does not have yet |
| Sealed pairing key, as in ACME? | no, sent as it is | it leaves only after the CA was recognised, over TLS that nobody else can speak |
| Key pair by the kit or by idp? | by the kit | GitHub makes it at the server and sends it; then it was in two places |
| Where does the private key lie? | in the program's store, as one text; the port says that it is a secret, and a program that can seal does | a file on a volume is one more thing to mount and to lose. Stolen with the database it is [T6](../../docu/threat-model.md#keys-and-tokens), for which there is *Connect anew* |
| Exchange by the calendar? | no | nobody has seen the key. After a restore of the program an exchanged one would be missing |
| How does the page hear that it is connected? | it asks every 2 s while it is open | a stream for one page is too much |

## Technical Context

**idp**: as it is, no new dependency; `jsonwebtoken` reads the proof. **Kit** 0.3.0: Go has all it needs in `go-jose` and the standard library; in Rust `aws-lc-rs`, which is compiled in already, becomes a direct
dependency for making keys. Versions are looked up when it is built.

**Testing**: only what is touched. Rules as tables; the store against PostgreSQL; the endpoint over TLS at the internal address; the kit against its test idp; stories through the contract.

## Constitution Check

| Principle | Result |
|---|---|
| I simple | one table, no new module, no job of its own: `tidy` drops what is over |
| II core | the states of a pairing in an aggregate; `connect` is one port method and one transaction |
| III contract | administrators over Connect; the registration has the form of a standard; `/ca` is named there since version 1.2.1, for whoever has no trust yet: [why](#complexity-tracking) |
| IV trust | idp calls nothing that a registration names; closed list of fields; both endpoints inside only |
| V real tests | the kit's test idp gets a CA of its own, a wrong one, and lost answers |
| VI versions | looked up when built |
| VII fails closed | connected opens nothing; no fingerprint, no connection; threats T45 to T50 |

## idp

### Core, `core/src/provider/`

| File | Holds |
|---|---|
| `pairing.rs` | the aggregate `Pairing`: *open* → *used*, *withdrawn*, *over*. Who made it, for which program or host, until when. `Registration::check`: the closed list, one origin |
| `asking.rs` | cut 2, the aggregate `Asking`: *waiting* → *refused*, *over*; approved it is gone. Its code, what it said, how many may wait. Planned as states of `Pairing`; but the two share no rule and no column but the end |
| `connect.rs` | use cases: `new_pairing`, `withdraw_pairing`, `register`; cut 2: `look_at_code`, `approve`, `refuse` |
| `client.rs` | `Client::renew(key)`: this key alone, proof *key*, PKCE required, whatever it was before |
| `ports.rs` | see below |

```rust
// Store
async fn add_pairing(&self, p: &Pairing, note: &Note) -> Result<()>;
async fn save_pairing(&self, p: &Pairing, note: &Note) -> Result<()>;
async fn pairing(&self, t: TenantId, id: Uuid) -> Result<Option<Pairing>>;
async fn pairing_with_key(&self, t: TenantId, hash: &[u8]) -> Result<Option<Pairing>>;
async fn pairings(&self, t: TenantId) -> Result<Vec<Pairing>>;
/// The program that proves itself with this key.
async fn client_with_key(&self, t: TenantId, key: &str) -> Result<Option<Client>>;
/// Adds or renews the program and uses the pairing up; `Kind::Conflict` if
/// somebody was faster, `Kind::Exists` if the id is taken.
async fn connect(&self, p: &Pairing, c: &Client, note: &Note) -> Result<()>;

// Signer
/// Reads a proof of possession: which key signed what, when. None if it does not hold.
fn read_proof(&self, token: &str) -> Option<Proven>;
```

`register` runs through the questions of [the contract](contracts/http.md#what-idp-does-with-it-in-this-order). `first_time` keeps the `jti`, as with assertions.

### Data

`0014_pairing.sql` (the next free number when it is built; other plans may be faster).

| Table | Columns |
|---|---|
| `pairings` | `id` (key), hash of the key, `name`, `host`, `renews` (a program), `made_by`, `made_at`, `ends_at`, `used_at` and `client_id`, `withdrawn_at`, `refused_at` |
| `askings` | cut 2 (`0016`): `id` (key), `key` (public, unique), `code` (unique), `host`, what it says about itself in the columns of `clients`, `from_address`, `asked_at`, `ends_at`, `refused_at`. Who decided stands in the log |
| `clients` | new: `software`, `software_version`, `software_accounts`, `connected_at`, `proved_at` |
| `client_secrets` | index on `(tenant_id, key)`; not unique, because keys that were brought by hand may stand there twice |
| `tenants` | cut 2: `programs_may_ask` |

- Tenant in every key, row level security, the test with a foreign tenant.
- `proved_at` is set by `redeem`, with the first code after `connected_at`.
- **Backup:** `pairings` and `askings` go to what is left out, beside `invitations`. So a restore ends them all without a line of code (T49).
- **Journal:** `client.connect` means "a program is lost", like `client.create`. `client.renew` ends all secrets of the program: the backup still holds the key that was replaced, perhaps because it was stolen (T36).

### Outside

| | |
|---|---|
| `server/src/pairing.rs` | the line and the two endpoints, listed in what the internal name serves |
| `server/src/sign.rs` | `read_proof`: `typ`, `ES256` only, the key out of the header |
| `idp client pair --host H [--name N] [--at HOST] [--for 1h] [--anew ID]` | prints the line. In the log as "command" |

`proto/idp/v1/pairing.proto`, `PairingService`:

| Call | Access | Cut |
|---|---|---|
| `NewKey(name, host, length, program)` → the line, once | act | 1 |
| `GetPairing(id)`, `ListPairings` | admin | 1 |
| `Withdraw(id)` | admin | 1 |
| `GetLine` → the public line | admin | 1 |
| `LookAtCode(code)`, `Refuse(id)` | admin | 2 |
| `Approve(id, code, name)` | act | 2 |

A tenant without an internal address has no pairing; the page says how to get one ([configuration](../../docu/configuration.md#internal-address)).

### Pages

| Cut | Page | |
|---|---|---|
| 1 | `/admin/programs/new` | begins with a choice: *It connects itself* or *By hand* (as today). The first: name and host if wanted, for how long, touch, then the line with *Copy* |
| 1 | the same page, waiting | "Paste this into the program." It turns into the page of the program as soon as it is connected, with *Who may use it?* in front |
| 1 | `/admin/programs/[id]` | what the program told and what is proved; *Connect anew*, with what it ends |
| 1 | `/admin/programs` | open pairing keys with their end, *Withdraw* |
| 2 | `/admin/connect` | the code, then who asks: the address largest, then name, from where, since when; *Connect* and *Refuse*. If the address belongs to a program: *Connect anew* instead |
| 2 | `/admin` | *Worth a look*: "Field Notes asks to be connected" |

Lengths by `Choose`, forms by `createForm`, no-fill on every field, the line too. A page for the narrow phone comes from the same parts.

## The kit, 0.3.0

```rust
let idp = Idp::open(line, About { address: "https://notes.example.org", software: "field_notes", .. }, store).await?;
match idp.state() {
    State::Off => …,                          // no line, nothing stored: own accounts only
    State::Asking { code, link, .. } => …,    // cut 2: show both
    State::Connected(c) => { let provider = c.provider(callback)?; let guard = c.guard(manifest, mode, store).await?; }
    State::Trouble(why) => …,                 // the program runs on; words for the page and for the log
}
idp.connect(line).await?;                     // pasted
```

- **Order:** read the line, make the key pair, **save**, then `/ca`, compare, register, save the answer. Killed at any point it goes on where it was. Two instances: `save` for the first time succeeds once; the port says "only if there is
  nothing yet".
- **What is stored counts.** Issuer, client id and key never change by a variable. `at` and `ca` of a line with the same issuer are taken, so that idp can move inside the house.
- **At every start** it compares its own address with the stored one. If they differ, it asks idp what is registered. If its own is not among it, it is a copy: it signs nobody in, sends no manifest, and says so (T50).
- **`invalid_client`** from idp: state *Trouble*, "idp does not know this program any more". It does not register again by itself.
- `Provider` and guard take either a secret, as today, or the connection. With a connection the provider pushes its requests and asks for tokens and keys at the internal address; only the browser goes to the public one. 002 needs the same.
- Programs that use 0.1 or 0.2 need not change anything.

## The template

- `<PREFIX>_IDP` / `_FILE`; together with the four settings of today: refused, one or the other.
- *Administration → Platform*: state, code and link while it asks, a field for the line. Only for administrators, with the password typed again; not if the setting is there.
- The row for the store, sealed if the project has a sealing key. Migration and test in both backends.
- `docu/publishing.md` of the template: one line instead of four settings.

## Order of work

1. Kit: line, key pair, `private_key_jwt`, pushed requests; its test idp learns to register. *Nothing of idp is touched.*
2. idp, cut 1: core, table, endpoint, command. A program can be connected by command from here on.
3. idp: calls and pages of cut 1.
4. Template, tried with a new project of each kind.
5. Cut 2 on top: states, code, page, kit, template.
6. When somebody works on a connected service: *Connect anew* instead of its secret.

After steps 2, 3, 4 and 5 one can stop.

**Before 002**, because the first two steps are what it needs as well. After the kit of [004](../004-permissions/plan.md), since 0.2.0 has to be out before 0.3.0.

## Kept possible

- **Outposts** (FR-402 of [005](../005-outposts/spec.md)) join with the same line; the pairing then says that it is one.
- **Several instances** ([013](../013-instances/spec.md)): `at` may stand in the line more than once, and the CA belongs to the installation, not to a machine. "Once" needs one instance that decides, like codes and
  invitations.
- **MCP clients** (FR-504 of [006](../006-machines-and-agents/spec.md)) are another case, at the public address and without a yes in advance. If they need RFC 7591, it is this reader with other rules, not this endpoint.

## Risks

| Risk | Answer |
|---|---|
| The one request without a checked certificate becomes the habit | it is a function of its own that takes no data and gives back a certificate only after comparing. A test holds that the test idp heard nothing from a program with the wrong CA |
| Who edits a container's settings by hand mangles the line (`#`, `&`) | `_FILE`; the page shows it quoted for shell and compose; the kit says which part is missing |
| Two programs under nearly the same name | the page shows the address wherever it shows the name, until it is proved |
| People approve without looking (cut 2) | the code; the address above all; it opens nothing. What is left stands in T47 |
| The kit's API changes for the third time in a week | the old way in stays; one release for both |

## If a decision is changed

| | Then |
|---|---|
| **K1** no: address and key in two fields | the kit takes two settings and puts the line together itself. The fingerprint needs a third, or is lost; without it T46 is open and FR-1207 goes. The page has two fields. *Only before step 1; later it stands in every program* |
| **K2** no: keys for several programs | a count beside the end in `pairings`; "used" becomes "used up"; the page lists what came by it. T45 gets worse: a leaked key works until its end. Such a key should then lead to *waiting* (cut 2) |
| **K3** no: a second yes also with a key | cut 2 comes first, a key only leads to *waiting* without the code. More of cut 2 before anything is useful |
| **K4** no: nobody asks without a key | cut 2 falls away: step 5, FR-1213, FR-1214, US5, most of T47. An agent then needs a key from Jean for each program |
| **K5** yes: scripts without a person | a lasting key with the one right to make pairing keys. That contradicts "no rights by a key" (T32, FR-502) and needs its own spec with [006](../006-machines-and-agents/spec.md). Nothing here changes |
| **K6** later | nothing changes but the order. 002 then builds key and pushed requests in the kit itself, and this becomes smaller |
| **K7** yes, now | cut 3: a list of known software in the web app, which fills in the form of *By hand*. No change in the backend, no part of the rest waits for it |

## Complexity Tracking

| Principle | What | Why the simpler way does not do |
|---|---|---|
| III "plain HTTP exists for the probes, the web app, the endpoints whose form a standard prescribes …" | `GET /ca` was in none of these groups. Added on Jean's yes (2026-12-26, version 1.2.1) | the line could carry the whole certificate, about 700 letters more; or the kit reads it out of the TLS connection, which needs code of our own at the most delicate place, in two languages |
