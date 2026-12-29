# Implementation Plan: Two instances

**Date**: 2026-12-26 | **Spec**: [spec.md](spec.md) | **State**: built on 2026-12-26 with the [decisions N1 to N7](../../docu/instances.md#decisions-that-are-jeans), both cuts at once.
[What came out differently](#what-came-out-differently).

## Summary

PostgreSQL copies, and holds back its answer until the copy has the change. idp decides one thing only: which of the two may write. So there is no exchange to write, no merging, and no rule for any table. New are a module `instance` in the core, two or three
columns in `installation`, a port between the two, one script, and in cut 2 the role `witness`.

```mermaid
flowchart TB
    subgraph one [instance 1]
        S1["idp serve<br/>core: instance"] -- "single rights:<br/>raise, wait for the copy or not" --> P1[(postgres:19)]
    end
    subgraph two [instance 2]
        S2["idp serve<br/>the same"] --> P2[(postgres:19<br/>copy)]
    end
    S1 <-- "8862: alive? which number?<br/>who writes? which keys?" --> S2
    P1 -- "5432: streaming,<br/>certificate on both sides" --> P2
    W["idp witness (cut 2)<br/>one file, one line"]
    S1 -.-> W
    S2 -.-> W
```

## An instance, from its start

```mermaid
stateDiagram-v2
    [*] --> asking
    asking --> writes: I am the writer,<br/>and one of the other two agrees
    asking --> copy: the other one writes,<br/>and my database follows it
    asking --> old: the other one writes,<br/>and mine does not follow
    asking --> closed: nobody answers
    closed --> asking: somebody answers,<br/>or "alone" by a person
    writes --> copy_missing: silent for 5 s
    copy_missing --> writes: caught up
    writes --> old: handed over
    writes --> closed: 10 s without<br/>a confirmed change
    copy --> writes: the last change says so,<br/>or taken over
    old --> asking: follow.sh
```

Only *writes* and *copy missing* have open addresses. In all other states idp answers its health check and the other instance, nobody else.

## Handing over

```mermaid
sequenceDiagram
    participant A as Ada
    participant I1 as instance 1
    participant P1 as its database
    participant P2 as the copy
    participant I2 as instance 2
    A->>I1: hand-over
    I1->>I2: up to date? key opens the proof? all key ids? version?
    I2-->>I1: yes
    I1->>I1: close both addresses, let requests finish
    I1->>P1: last change: writer 2, number 8
    P1->>P2: has it on disk?
    P2-->>P1: yes
    P1-->>I1: confirmed
    I2->>P2: reads: I am the writer, number 8
    I2->>P2: raise
    I2->>I2: bring the tables up to date, open, write a backup
    I1-->>A: instance 2 writes. Now follow.sh here
```

The last change *is* the hand-over. Whatever came before it is there when it is there; so nobody has to compare positions, and an instance 1 that is started again reads in its own database that it no longer writes.

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| Who copies? | PostgreSQL, streaming, synchronous | it is exact, down to sequences and triggers' results, and we write nothing. Logical copying knows neither changes of tables nor sequences, and [conflicts stop it](../../docu/instances.md#and-the-rest) |
| Who manages it? | `serve` itself, with single rights at its database; copying anew is a script | the first draft had a program beside each database, a Patroni in small. Raising a copy and switching the waiting are SQL, so it is not needed. What is not SQL is only throwing data away and fetching it again, and a person or a timer may start that |
| Patroni, pg_auto_failover? | no | [reasons](../../docu/instances.md#2-one-writes-the-other-takes-over): the third place could open the databases, or PostgreSQL 19 is missing. **If the first task fails, this question is open again**, and pg_auto_failover is the first to look at |
| Where does "who writes" stand? | in `installation`, so in both databases; in cut 2 at the witness as well | a file beside the database could contradict it |
| `epoch` or a number of its own? | its own, `term` | `epoch` means "history was cut", programs compare everything then, and the journal of another epoch does not fit a backup. A hand-over cuts nothing. `take-over --the-other-is-off` may cut, so there both rise |
| How does the witness decide? | compare and set on one line | not a vote among equals with terms and logs. The two instances never have to agree with each other through it, only ask who was first |
| What if the witness lies? | each instance also has to miss the other one itself | then two writers need a lying witness **and** a broken line between the two |
| Clocks | each instance measures time spans with its own clock; none is ever compared | a clock that is wrong cannot let two write: a change needs the copy or the witness's line. It can only let one that is cut off *answer* a few seconds too long |
| Waiting for the disk of the copy, or until it shows there? | its disk (`synchronous_commit = on`) | nobody reads at the copy |
| Coming back | always a full copy | `pg_rewind` is for large databases ([PostgreSQL](https://www.postgresql.org/docs/19/warm-standby-failover.html)). One way that is always taken is a way that works |
| Port refused, or a page "not me"? | refused | every client then tries the next address by itself, without knowing us |
| An address that moves (VRRP)? | not needed. Works, too, if an installation has one | one more program with an opinion about who is alive |
| Pages for all this? | reading in *Health*; acting by command only | whoever hands over has the machine in hand anyway, and it needs no idp ([rule](../../docu/operations.md#nothing-that-repairs-idp-may-need-idp)) |

## Technical Context

**Versions**: PostgreSQL 19 on both sides, the same minor version within a day of each other. No new dependency: `rustls`, `rcgen` and `sqlx` are there. Looked up again when it is built (VI).

**Size** (an estimate, lines without tests): cut 1 about 1,000, of them 250 in the core; cut 2 about 600. For comparison: the exchange between the nodes of edgegate, the author's reverse proxy and the nearest thing we have to way 1, has about 4,500, and an end-to-end test of 3,900.

**Testing**: rules as tables and random courses in the core, without anything else. Everything that touches a database: two real ones in containers, in CI. Locally only what was changed.

## Constitution Check

| Principle | Result |
|---|---|
| I simple | cut 1: no new role, no new program. Cut 2: a third role, [below](#complexity-tracking) |
| II core | who may write is a function of what is known: no clock, no network, no SQL. The module's ports are `Copying`, `Other`, `Witness` |
| III contract | nobody calls this from outside; the port between the instances is plain JSON over TLS between two of the same program, [below](#complexity-tracking) |
| IV trust | the port between them knows one key, the one of the other; everything else is refused before a byte is read |
| V real tests | two real databases, real processes, real kills. The random courses are of the rules, not in place of them |
| VI versions | none added |
| VII fails closed | nobody answers: closed. "One writer" stays; cut 2 adds "at a time" |

## The core: `core/src/instance/`

| File | Holds |
|---|---|
| `mod.rs` | `Standing`: number, writer, alone since, by whose word. `View`: my database (writes, copies, broken), the last confirmed change, what the other and the witness said and how long ago. `next(&View) -> Step` |
| `witness.rs` | cut 2: the line and its three changes: *alone*, *together again*, *take over*; each names the number it was decided for |
| `ports.rs` | see below |

```rust
pub enum Step {
    Open,                 // writes, addresses open
    Close(Why),           // addresses closed, the reason for page, log and mail
    WaitForCopy(bool),    // the database waits for the copy, or not
    Raise,                // the copy becomes the writer
    Ask(Change),          // cut 2: the witness, then look again
    Person(Why),          // nothing goes on by itself
}

pub trait Copying {
    async fn standing(&self) -> Result<Standing>;       // also from a copy
    async fn role(&self) -> Result<Role>;               // writes, copies, how far
    async fn confirm(&self) -> Result<()>;              // a change of its own, every 2 s
    async fn wait_for_copy(&self, yes: bool) -> Result<()>;
    async fn hand_to(&self, s: &Standing, notes: &[Note]) -> Result<()>;
    async fn raise(&self) -> Result<()>;
}
```

Two orders matter, and the tests of the rules look for them:

- **Going alone** (cut 2): first the witness's line, then the database stops waiting. **Together again**: first the database waits, then a change of its own has arrived, then the witness's line. The other way round there is a moment in which the copy
  may take over without having everything.
- **Taking over**: first the witness's line, then *raise*, then the number in the database. If it dies in between, it reads at its next start at the witness that it is the writer, and goes on.

## The server

| | |
|---|---|
| `server/src/instance/` | adapter of the three ports; the loop: look, `next`, do it, every second |
| `lib.rs` | today's start becomes "open": bring the tables up to date, check the key, open the addresses, the clockwork. "Close" ends it within 5 s. Without `IDP_OTHER` it opens at once, as today |
| health check | gets an address of its own inside the container, since the others are closed at the copy. A copy that copies is healthy |
| `audit` | `instance.hand_over`, `instance.take_over`, `instance.alone`, `instance.together`. For a restore they mean nothing, but `every_action_has_a_meaning` wants them named |

**The user of the database** gets single rights and stays without superuser: `EXECUTE` on `pg_promote` and `pg_reload_conf`, `ALTER SYSTEM` on `synchronous_standby_names`, membership in `pg_read_all_stats` to see how far the copy is.
That is no more power than it has: all of idp's data is its own already.

**A second user, `copy`**, may do nothing but copy, comes from one address only, and proves itself with a certificate. Whoever has its key has the whole database, sealed: it counts like a backup without encryption.

**A dead copy must not fill the disk**: PostgreSQL keeps [without a limit](https://www.postgresql.org/docs/19/runtime-config-replication.html) what a copy has not fetched. `max_slot_wal_keep_size` gets 2 GB; whoever is further behind is copied anew.

**After a crash**, PostgreSQL counts changes that were still waiting for the copy [as confirmed](https://www.postgresql.org/docs/19/warm-standby.html). At a writer that was replaced meanwhile they are a history that never was. That is why no instance opens without
asking (FR-1306), and why its old data is not simply taken along.

### Data

`00NN_instances.sql` (the next free number when it is built):

| Table | Columns |
|---|---|
| `installation` | new: `term` (0: there is one instance), `writer`, `alone_since`, `alone_by` (`itself`, `person`) |

A restore sets them back to one instance.

### Settings and commands

| | |
|---|---|
| `IDP_INSTANCE` | `1` or `2` |
| `IDP_OTHER`, `IDP_OTHER_CERT_FILE` | address and certificate of the other one. Not set: there is one instance |
| `IDP_INSTANCE_KEY_FILE`, `IDP_PEER_ADDR` | its own key; where it listens for the other (`:8862`) |
| `IDP_WITNESS`, `IDP_WITNESS_CERT_FILE` | cut 2 |
| `idp instance new-key` | makes key and certificate; the certificate goes to the other machine |
| `idp instance status`, `hand-over`, `take-over --the-other-is-off`, `alone` | |
| `idp witness` | cut 2: the third role; key, two certificates, one file |

### deploy/

| File | |
|---|---|
| `compose.second.yml` | what is added to `compose.yml` on both machines: port of the database for the other machine only, certificates, `cluster_name`, the two addresses |
| `follow.sh` | stop idp; if there is data that writes: `idp backup now`, then put it aside; fetch the copy (`pg_basebackup -R`, with a slot); start. The data put aside is deleted at the next run |
| `update.sh` | unchanged: it is given to the copy, then `hand-over`, then to the other one |
| `witness.yml` | cut 2 |

`scripts/release.mjs roll-out` stays as it is and is run twice. `docu/deployment.md` gets "A second instance" and "A new version, with two".

### Pages

*Administration → Health*, one more part: two boxes, who writes, since when, up to date or since when not, versions, the witness; what to type if something is to be done. Nothing without a second instance.

## What a program notices

Nothing new. Its long poll breaks, it tries again after up to 3 s, at the next address of the same name; the numbers of the events go on, because the database is the same. After `take-over --the-other-is-off` it sees a new `epoch` and [compares](../../docu/confirmed-sign-in.md#after-a-gap).
[Pairing](../../docu/pairing.md): the CA belongs to the installation, so the line stays valid; `at` is a name with two addresses.

## What came out differently

| Planned | Built | Why |
|---|---|---|
| a number that goes up by one | numbers of instance 1 are odd, those of 2 even, and a person's word takes the time as its number | the random courses found two instances that took the same number after two words of a person |
| ports `Copying`, `Peer`, `Witness` in the core | `next(&View) -> Step` and nothing else | every step has one implementation; the courses need the rule alone |
| `take-over` may be followed by the old one coming back at any time | the old one stays off until the witness knows, or it was copied anew; the command says so | a person's word while the witness was silent, then the old one back: two writers. Found by the courses, too |
| the hand-over uses what the other one said last | it asks anew at that moment | the other one had been started again with other keys 1 s before; found from end to end |
| the hand-over refuses a copy that lacks something | it looks again for up to 2 s first | a copy is measured against the look before; if that was only milliseconds ago, a copy that keeps up lacks what is on its way. Found from end to end, under load |
| | a copy that lacks a key does not ask the witness, and refuses `take-over` | else the place would be taken by somebody who cannot open |
| a change of the database's settings by `ALTER SYSTEM` survives | the name of the copy comes along with the copy and is taken out before it is raised | else the new writer waits for itself for ever |

What was tried first is in [instances](../../docu/instances.md#tried).

## Complexity Tracking

| Deviation | Why | What simpler thing does not do |
|---|---|---|
| A third role, `witness` (I: "the binary has two roles") | with two places nobody can tell "dead" from "cut off" | Patroni with etcd: five more programs and a third place that has power over the databases. **Needs an amendment, version 1.3.0** |
| Our own rules for who writes | the ready ones trust the third place with too much, or do not know PostgreSQL 19 | a script that raises the copy when a ping fails: this is exactly how two writers come about |
| JSON between the two, not in `proto/` (III) | it is not an interface of the backend: same program, same version or the one beside it | a Connect service would be generated for the web app as well |

VII gets "one writer *at a time*; who it is can change, two never".

## Risks

| Risk | Against it |
|---|---|
| A mistake in the rules lets two write (cut 2) | the copy confirms every change: an old writer cannot have anything confirmed, whatever it believes. The rules decide who may *stop waiting*, and that is one place |
| A person takes over while the other one still runs (cut 1) | the command is called what it assumes, and asks the other one first: if it answers, it refuses and offers `hand-over`. If it does not answer and runs all the same, both write until somebody sees it. This is the price of cut 1 |
| The second instance makes the first one worse: it stumbles, and both stand still | the writer goes on alone after 5 s. The hangs that this costs are counted and shown |
| Nobody practises, and then it does not work | handing over **is** the way to update. It is practised with every version |
| It lulls | the backup stays, and its drill |
