# Feature Specification: Service identity, a program acts for itself

**Created**: 2026-12-28 · **Status**: built, not released ([decisions](#decisions-that-are-jeans)) ·
**Needs**: cut A of [004](../004-permissions/spec.md), [006](../006-machines-and-agents/spec.md), cut 1 of [012](../012-pairing/spec.md)

**Input**: a program that is connected with idp gets a role in another program itself, instead of working there with the key of a person.

[Plan](plan.md), [what goes over the wire](contracts/http.md), [how to use it](../../docu/programs.md#a-program-in-another-one). In the examples *Digest* writes a summary of what is new every night, and reads the pages of *Field Notes*
for it. Ada administers.

## In short

- A program has had an identity since [pairing](../../docu/pairing.md): a name, a page at idp, and a private key that it made itself and that nobody has ever seen. It is only used towards idp today.
- **New: a role can be given to a program**, as it is given to a person or a group. "Digest is Reader in Field Notes."
- The role travels in the bundle of rights that Field Notes fetches anyway, and with it the **public** key of Digest.
- Digest signs a short proof for each call: *I am Digest, this is for Field Notes, now.* Field Notes checks it with what it has, without asking anybody.
- So there is no secret that somebody carries, stores twice, forgets or has to replace, and what Digest does is written down as Digest's.

## What is missing today

| Today: a key of Ada's, put into Digest | What is wrong with it |
|---|---|
| It has Ada's rights, cut to its limit | the night's work hangs on what Ada may do. Take a role from her, and Digest stands still |
| It ends when Ada's account is suspended, or she sets a new password by mail | right for an agent that works for her; wrong for a program that does not |
| The log of Field Notes says *Ada (script: digest)* | Ada did nothing |
| Its secret is carried once by a person, and lies in the settings of Digest | a copy in a chat, a backup or a log is good until somebody notices. An end makes it stop by surprise, none makes the copy good for ever |

[M1](../006-machines-and-agents/plan.md#decisions) decided that a key is the service account, because its rights are its owner's in any case, "so an account of its own would have nothing of its own". That holds for a
key. A program has something of its own: a key pair, a page, an administrator who connected it, and an end. This is what the first [decision](#decisions-that-are-jeans) is about.

## Three who ask

| | A person | A key (agent, script) | A program for itself |
|---|---|---|---|
| Works for | themselves | its owner | nobody but itself |
| May do | what their roles contain | the same, cut to its limit | what **its own** roles contain |
| Gets it from | an administrator | its owner | an administrator |
| Proves itself with | a session | a secret, shown once | a signature of its own, new for each call |
| Roles for everyone, roles of groups | yes | through its owner | **no**, only what was given to it by name |
| `person_only` | yes | never | never |
| What manages | yes | only by name | if a role that it was given contains it: [S3](#decisions-that-are-jeans) |
| `proof` (signed in lately, second factor) | after signing in again | never | never: a program signs in nowhere |
| Rules for *everybody*, for *keys and agents* | the first | both | both |
| Rules for people and groups | yes | as its owner | no |
| Ends with | the account | the account, its end, its owner's wish | the program at idp, the end of the role, an administrator |
| In the log | Ada | Ada (agent: claude) | Digest (program) |

**Why roles for everyone do not count.** *Everyone* means people. In many programs the role for everyone may already write; if it counted, there would be no program that may only read.

## User Scenarios & Testing

### User Story 1 - A program gets a role (Priority: P1)

1. **Given** both are connected with a key of their own, **When** Ada opens *Give a role* in Field Notes, **Then** *Who* offers programs beside people and groups, and Digest is among them.
2. **When** she chooses *Reader*, **Then** she reads before saving: "Digest can now: Read pages", and "Whoever may use Digest may see there what it reads here".
3. **Then** Digest stands under *Who* on the page of Field Notes, with the role, by whom, since when and why; and Field Notes stands on the page of Digest under *What it may do elsewhere*.
4. **Given** she wants less than any role of the program has, **Then** an own role does it, as for people.
5. **Given** the role contains something that manages, **Then** the page names it, and she confirms with a touch.
6. **Given** a program that connects with a secret, or is finished software, **Then** it is shown but cannot be chosen, with the reason: "Connects with a password. *Connect anew* gives it a key of its own."
7. **Given** Field Notes does not understand roles of programs yet, **Then** the page says so instead of giving a role that does nothing.

### User Story 2 - Nobody carries a secret (P1)

1. **When** Digest calls Field Notes, **Then** it is let in with the rights of its role, and neither its settings nor those of Field Notes contain anything secret for it.
2. **When** it tries to write, **Then** it is refused, and the refusal says what is missing.
3. **Given** a proof that Digest made for Field Notes, **When** somebody shows it at another program, at idp, a second time, or two minutes later, **Then** it is refused.
4. **Given** a proof signed by another key under Digest's name, **Then** it is refused.
5. **Given** a program without a role in Field Notes, **Then** it is refused, however well it proves who it is.

### User Story 3 - It ends (P1)

1. **When** Ada takes the role away, or removes Digest from idp, **Then** Field Notes refuses it within 2 s.
2. **When** she connects Digest anew, **Then** proofs of its old key are refused within 2 s, and the new one works without giving the role again. The page on which she makes the new line names what comes with it: "Digest is
   Reader in Field Notes" ([S4](#decisions-that-are-jeans)).
3. **Given** the role has an end, **Then** it ends to the second, and *Worth a look* says so three days before, as for people.
4. **Given** Ada herself leaves, or loses all her roles, **Then** Digest goes on.

### User Story 4 - idp is away (P1)

1. **Given** idp is away, **When** Digest calls, **Then** Field Notes lets it in as before: nothing has to be fetched for a proof.
2. **Then** after 15 minutes nothing works that manages, and after 24 hours nothing at all, as for people.
3. **Given** Field Notes was started anew meanwhile, **Then** it goes on with the copy on its disk.

### User Story 5 - Who was it? (P1)

1. **Then** the log of Field Notes says *Digest (program)*, never the name of a person; the line of the guard names program, action, answer, role and version.
2. **Then** idp's log says who gave or took the role, and when.
3. **Then** idp shows when Digest last used it. **Not** what it did: idp is not asked and does not know.
4. **When** Ada asks *Why not?* for Digest, **Then** she gets the same steps as for a person.

### User Story 6 - What was there before (P1)

1. **Then** keys of agents and scripts, connected apps and the own keys of programs work without a change.
2. **Given** a program with an older kit, **Then** it gets the same bundle as before, byte for byte.
3. **Given** idp goes back to the version before, **Then** no role of a program becomes a role of anybody else.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-1601 | A role of a program can be given to another program of the same tenant that has a key of its own (EC on P-256). For the whole program, with an end and a reason if wanted; without an end to begin with. Not to itself | US1 |
| FR-1602 | A program has exactly the roles that were given to it by name: nothing by *everybody*, by a group, or by being let in | US1; a role for everyone that may write |
| FR-1603 | Giving, taking and every other change is weighed as for people ([T40](../../docu/threat-model.md#services-outposts-tenants)): a program is one of those who gain or lose, also when a new manifest or an own role brings it more | a manifest that widens a role that only a program has: waits |
| FR-1604 | The effect names what manages, and that whoever may use the one program may see through it what it reads in the other (T64) | US1.2, US1.5 |
| FR-1605 | The bundle of a program carries, in a new format, the programs that have a role in it: id, name, public keys, roles. Older kits get what they got | US6.2 |
| FR-1606 | A program proves itself with a signature for one other program, good for 60 s, once. [Form](contracts/http.md#the-proof). idp is not asked, neither by the one nor by the other | US2, US4 |
| FR-1607 | The kit makes the audience of a proof out of idp's address and the id in the program's own settings, never out of anything that the other side has said (T62) | an answer that names another audience changes nothing |
| FR-1608 | idp takes no proof for programs in place of the assertion by which a program proves itself to idp, and no program takes such an assertion | both, tried at the other |
| FR-1609 | `person_only` and `proof` are a no for programs. Rules for *everybody* and for *keys and agents* hold for them. Conditions about signing in are never met; a network is, as for keys | cases for both languages |
| FR-1610 | Fresh as for people: [the same numbers](../../docu/design.md#numbers) | US4 |
| FR-1611 | A program that is removed, gets a new key or loses its role: the others know within 2 s, if they are connected | US3 |
| FR-1612 | A program that finds out that it is a copy ([T50](../../docu/threat-model.md#services-outposts-tenants)) signs no proof | the database of Digest at another address |
| FR-1613 | The log of the program that answers says *name (program)* and keeps the id; the kit gives both. A program is never put in place of a person or an account | US5 |
| FR-1614 | The program that answers says which of its data a program reaches. The kit hands it over as something of its own and not as a person, so that this cannot be forgotten | a program that was not changed for it refuses |
| FR-1615 | *Connect anew*, and the page on which somebody approves a program that asks with a known address, name the roles that the program has elsewhere (T65) | US3.2 |
| FR-1616 | After a restore no role is back that was taken from a program after the backup, and no key that was replaced ([T36, T49](../../docu/threat-model.md)) | the drill |

### What the program that answers has to decide itself

A role says *what* may be done, not *with whose data*. A person brings an account, and with it their notebooks, their organisation, their tickets. A program brings nothing. So each program that takes others in needs one
sentence of its own: which data do they reach? Field Notes may say "all shared notebooks"; an inbox with organisations will want an administrator of the organisation to let the program in. Until it has said so, the
answer is: none. This is the real work of moving a program, and no kit can take it over.

## What can move afterwards, and what stays

| | | Why |
|---|---|---|
| Own programs that fetch from or bring to another one for themselves | **move**, one pair after the other | both are connected by a line; the one that answers has a manifest and says which data are reached |
| Keys that a program issues to other programs, such as those by which programs send their reports to an inbox | **can move**, once the inbox has an action for sending and knows which program belongs to which of its entries | the same case, more work at the inbox |
| Agents such as Claude, scripts of a person, connected apps | **stay keys** | they work in place of a person, and shall never do more than that person may (M1, FR-502) |
| The reverse proxy | **stays independent** of idp | whoever controls idp must not control what rolls out ([decided](../../docu/permissions.md#one-account-one-source-of-rights)) |
| A program that others install as well | **keeps keys of its own** | elsewhere there is another idp, or none. A role from idp can only come on top |
| idp itself, when it sends a report | **keeps its key** | it is no program of its own, and nothing that repairs it may need it |
| A part of a program on another machine without pages of its own, for example a worker | **keeps its key** for now | connecting wants an address to which people come back. *Later* |
| Finished software with OpenID Connect | does not take part | it has a password at idp and no kit |

Order for each pair: the kit of the one that answers, its manifest, its sentence about the data; then the role; then the one that asks; then the old key ends. Both work beside each other until then.

## Not here

- **A program that acts for the person who is using it just now** (token exchange, RFC 8693). A program with a role acts for itself; that it does so for Ada is its own word and is written down as such at most.
- Programs in groups, roles for "all programs", a role in all programs at once.
- A program that asks for a role by itself, as agents can. An administrator who connects two programs knows it.
- Telling a program where the other one is. Address and id of the other stand in its settings.
- Programs of other tenants, or at another idp.
- Programs without a kit: checking a proof is the work of the kit. [AuthZEN](../006-machines-and-agents/contracts/http.md#authzen) stays for people and keys.

*Later*, if there is a need: programs without an address; "has a role and has not used it for 90 days"; rules for programs alone.

## Success criteria

- **SC-1601** A first pair works for a week, and the key that it had before is ended at the program that answers. Nothing secret for it is left in the settings of either.
- **SC-1602** From taking a role to the first refusal: 2 s in 99 of 100.
- **SC-1603** With idp switched off for an hour the pair goes on working.
- **SC-1604** Kits in Go and Rust give the same answers to the same cases, among them each threat of the [plan](plan.md#threats).

## Decisions that are Jean's

All four decided on 2026-12-28, as recommended. [What hangs on each](plan.md#if-a-decision-is-changed), should one be changed.

| # | Question | Decision | What it was weighed against | Hard to change later? |
|---|---|---|---|---|
| S1 | Does M1 get a supplement? | **yes:** "M1 holds for whatever works in place of a person. A program that works for itself is no key: it gets roles of its own, from an administrator." No new kind of account; the program that is there already is the identity | no: keys without an end go on doing this work | no |
| S2 | How does a program prove itself at another? | **by a proof that it signs itself**, for one program, 60 s, once. Works while idp is away, idp keeps and issues nothing | by a token that idp issues every hour: less code in the kit, but every pair stands still an hour after idp does ([compared](plan.md#how-a-program-proves-itself)) | **yes**: it stands in every kit |
| S3 | May a program manage or delete things in another? | **if a role that it was given contains it.** An administrator gives it by name and with a touch, the page says what it is; `person_only` never | never, whatever the role contains. Then such work goes on with a key, which may do it | no; loosening is easier than tightening |
| S4 | Does *Connect anew* take the roles in other programs along? | **yes.** The line was made with a touch, for this one program, for an hour, and the page names the roles | they rest until somebody confirms them once more. Safer if the line is stolen, one more step each time. [K3](../../docu/pairing.md#decisions-that-are-jeans) said "it opens nothing"; for a program with roles elsewhere that is no longer the whole truth | no |
