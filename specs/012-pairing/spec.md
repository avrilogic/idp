# Feature Specification: Pairing, a program connects itself

**Created**: 2026-12-26 · **Status**: [decided](../../docu/pairing.md#decisions-that-are-jeans); cuts 1 and 2 are built in 1.0.0, cut 3 is not ·
**Needs**: [009](../009-sign-up-and-kit/spec.md), cut A of [004](../004-permissions/spec.md). Not 002, and comes before it

**Input** (Jean, 2026-12-25, in short): a "USB port" for services. A tool gets idp's address and connects itself: it asks and is approved, or it gets a pairing key, pasted or as an
environment variable, or a script makes the project. It says by itself what it is called, what can be set for it, and whether its people's data can be maintained from there.

Design, comparison, sources: [pairing](../../docu/pairing.md). [Plan](plan.md) · [contract](contracts/http.md)

Built in cuts, each useful alone: **1** with a pairing key, **2** asking without one, **3** recipes for finished software (not planned here).

## User Scenarios & Testing

Ada administers. *Field Notes* is a new program made from the template.

### User Story 1 - Connected with one line (cut 1, Priority: P1)

1. **When** Ada makes a pairing key, **Then** she confirms with a touch and sees one line, once.
2. **When** she pastes it into Field Notes, or starts it with the line in its environment, **Then** it is connected within 5 s, and idp's page changes by itself to "Field Notes is connected".
3. **Then** nobody can sign in there yet; Ada chooses on the same page who may, and as what.
4. **Given** she gave no name, **Then** it has the one the program tells, and she can change it.
5. **Then** no lasting secret was shown or carried anywhere.

### User Story 2 - The key is worth little (cut 1, P1)

1. **Given** it was used, **When** a second installation tries it, **Then** it is refused, runs without idp and says so.
2. **Given** it is too old or withdrawn, **Then** the same.
3. **Given** the answer got lost, **When** the same program asks again, **Then** it gets the same answer and there is one program.
4. **Given** two instances start at the same moment on one database, **Then** there is one key pair and one program.
5. **Given** it was made for `notes.example.org`, **When** a program at another host uses it, **Then** it is refused, and the log says so.

### User Story 3 - A false idp learns nothing (cut 1, P1)

1. **Given** a server with another CA under idp's internal name, **Then** the program ends the connection before it sends its key, its name or anything else about itself.
2. **Given** a line without a fingerprint, **Then** it is refused with the reason.

### User Story 4 - Connecting anew (cut 1, P1)

1. **Given** Field Notes was installed anew with an empty database, **When** Ada presses *Connect anew* and uses the line, **Then** id, people and roles are as before, and the old key is refused at once.
2. **Given** a program with a secret, **Then** the same turns it into one with a key.
3. **Given** a program was removed, **Then** neither its key nor a used line brings it back, and it does not ask by itself.
4. **Given** a copy with the same database runs at another address, **Then** it says so and sends no manifest.

### User Story 5 - The program asks (cut 2, P1)

1. **Given** only the public line, **When** Field Notes starts, **Then** it shows a code and a link, and idp's first page says that a program asks.
2. **When** Ada follows the link or types the code, **Then** she sees address, name, where from and since when; with a touch it is connected, and she chooses who may use it as in US1.3.
3. **Given** she opens it from the list, **Then** she cannot approve without the code.
4. **Given** she refuses, **Then** the program says so and does not ask again by itself.
5. **Given** the address belongs to a program already, **Then** she reads that and chooses between *Connect anew* and refusing.
6. **Given** asking is switched off, or it comes in by the public address, **Then** nothing is stored.

### User Story 6 - What was there before (P1)

1. **Then** programs with a secret, finished software and `idp client create` work without a change.
2. **Given** idp cannot be reached or refuses, **Then** the program starts all the same, with accounts of its own.

## Requirements

| | Requirement | Cut | Accepted when |
|---|---|---|---|
| FR-1201 | One line: public address, internal address, fingerprint (SHA-256 of the CA's certificate), pairing key if there is one. [Form](contracts/http.md#the-line). The kit reads it in Rust and Go by the same cases, and never prints the key | 1 | cases, each spoiled once |
| FR-1202 | A pairing key adds one program or renews one named program. Once; 1 h, up to 7 days; stored as hash; made with a touch or by `idp client pair` | 1 | US1, US2 |
| FR-1203 | `POST /oauth/register` as in RFC 7591 with the pairing key as initial access token, at the internal address. Whoever is known by their public key gets what is registered, and nothing changes | 1 | US2.3 |
| FR-1204 | The sender proves that it holds the private key, for this request (DPoP proof, at most 60 s old) | 1 | foreign key, old proof, other address |
| FR-1205 | Only the fields of [the list](../../docu/pairing.md#what-the-program-tells) are read. Keys by value, all addresses of one origin. **idp calls no address because of a registration** | 1 | `jwks_uri`, `logo_uri`, claims, a second origin (T48) |
| FR-1206 | Program, use of the key and log entry are one transaction. Nobody may use the program afterwards. The manifest follows on the way of FR-302, and counts at once because nobody gets anything by it | 1 | US1.3; broken off in between: nothing is there |
| FR-1207 | The kit compares the fingerprint before it sends anything, and then trusts this CA only | 1 | US3 (T46) |
| FR-1208 | The kit saves the key pair before it asks, and ignores the pairing key once connected | 1 | US2.4; killed at every step, started again |
| FR-1209 | *Connect anew* ends all earlier secrets and keys at once and keeps everything else | 1 | US4 |
| FR-1210 | A restore ends open pairing keys and waiting programs | 1 | T49 |
| FR-1211 | The page says what the program told and what is proved. The address counts as proved with the first completed sign-in | 1 | |
| FR-1212 | `idp_accounts` is shown; what it names is off until an administrator allows it and the phase for it is built | 1 | |
| FR-1213 | Asking: internal address only, can be switched off, 20 waiting, 3 for each network address, 24 h, 8 kB. Code of 8 letters as in RFC 8628, section 6.1 | 2 | US5 (T47, T28) |
| FR-1214 | Approving needs the code and a touch | 2 | US5.3 |
| FR-1215 | In the program only an administrator who types the password again can paste a line, and not if one is set by the environment | 1 | T46 |
| FR-1216 | The template has the setting `<PREFIX>_IDP` / `_FILE` and the page; the four settings of today go on working | 1 | US6 |

## Success criteria

- From "new pairing key" to the first person signed in: under a minute, with one line carried and no other setting.
- An agent can deploy a new program that uses idp without ever seeing a secret (cut 2).
- Each threat T45 to T50 has a test that fails without its answer.

## Not here

Reusable keys; a registration that is open to the internet; programs that cannot reach the internal address (they stay with a secret); exchange of keys by the calendar; MCP clients
([006](../006-machines-and-agents/spec.md), FR-504); joining of outposts ([005](../005-outposts/spec.md), FR-402), which should use this.
