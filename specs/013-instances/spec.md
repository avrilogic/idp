# Feature Specification: Two instances

**Created**: 2026-12-26 · **Status**: built in 1.0.0, both cuts ([decisions](../../docu/instances.md#decisions-that-are-jeans)) ·
**Needs**: 001. Better after [012](../012-pairing/spec.md) and [002](../002-confirmed-sign-in/spec.md), and before [005](../005-outposts/spec.md)

**Input** (Jean, 2026-12-25, in short): what if idp fails? The services run at more than one place; idp is small, so several instances that keep each other up to date. Every record has a version, whoever does not have
the newest takes it over; no hash tree, no chain; if two change at once, the later one wins.

Comparison, reasons, sources: [instances](../../docu/instances.md). [Plan](plan.md)

**What this takes of the idea, and what not:** several instances that are always up to date, and nobody has to do anything (cut 2): yes. That both write and versions decide between them: no,
[because](../../docu/instances.md#1-both-write-versions-decide) suspending, codes that count once and names that exist once do not bear it. This spec replaces the standby of the earlier plan (005, FR-409).

Built in cuts, each useful alone:

| Cut | Brings |
|---|---|
| **1** | two instances, one writes; handing over and taking over **by command** |
| **2** | a witness at a third place; taking over **by itself** |

Words: the **writer** answers and changes; the **copy** has everything and waits; the **witness** knows who writes.

## User Scenarios & Testing

Ada has the machines. Instance 1 writes, instance 2 is the copy, on another host.

### User Story 1 - The machine gets work (cut 1, Priority: P1)

1. **When** Ada gives `idp instance hand-over`, **Then** instance 2 writes within 10 s, and a program and a browser that come afterwards notice nothing.
2. **Given** Bob is signed in, in the middle of signing in, or a program holds a code of his, **Then** all of it goes on at instance 2.
3. **Given** the copy is behind, has another sealing key, or a version that does not fit, **Then** the command refuses, says which, and instance 1 goes on.
4. **Given** instance 1 is back after its work and copied anew, **When** Ada hands over again, **Then** it is as before.

### User Story 2 - A new version (cut 1, P1)

1. **When** the copy gets the new image first and is then handed over to, **Then** idp was away for no longer than in US1, the change of the tables included.
2. **Given** the new version misbehaves, **When** Ada hands back to instance 1 with the version before, **Then** it works on the new tables, and nothing that happened in between is lost.

### User Story 3 - The machine dies, somebody is there (cut 1, P1)

1. **Given** instance 1 is off, **When** Ada gives `idp instance take-over --the-other-is-off` at instance 2, **Then** it says how old its copy is and since when the other may have gone on alone, and after her word it writes.
2. **Then** nobody makes a new factor, and whoever was signed in still is.
3. **Given** instance 1 comes back, **Then** it does not write and answers nobody; it says that it has to be copied anew. Programs take nothing from it.
4. **Given** instance 1 went on alone before it died, **Then** what it knew alone is not thrown away when it is copied anew: it lies in an encrypted backup beside it.

### User Story 4 - The machine dies at night (cut 2, P1)

1. **Given** nobody is there, **When** instance 1 loses its power, **Then** instance 2 writes within 45 s, and every administrator gets a mail.
2. **Given** a thousand changes were being confirmed at that moment, **Then** every one of which somebody was told is there.
3. **Given** Bob was suspended one second before, **Then** he is suspended.

### User Story 5 - Alive, but useless (cut 2, P1)

1. **Given** the disk of instance 1 is full, or it cannot save anything for 15 s, **Then** it gives up by itself and instance 2 writes.
2. **Given** instance 1 sees neither the copy nor the witness, **Then** it answers nobody after 10 s.
3. **Given** the line between the instances and the witness is cut, **Then** nothing happens at all; the page says that the witness is missing.
4. **Given** both take turns failing, **Then** after the third time in a day it stays where it is and asks for a person.

### User Story 6 - Seeing it (cut 1, P2)

1. **When** Ada opens *Administration → Health*, **Then** she sees who writes, whether the copy is up to date, both versions, and the last time it changed.
2. **Given** the copy is missing for 10 min, **Then** she gets a mail, once a day.

### User Story 7 - Whoever has one, keeps one (cut 1, P1)

1. **Given** an installation without a second instance, **Then** nothing is different: no new setting, no new program, the same database image.

## Requirements

### Cut 1

| | Requirement | Accepted when |
|---|---|---|
| FR-1301 | Two instances, each complete: idp, PostgreSQL, sealing key. One writes. The copy opens neither the public nor the internal address, and its database refuses changes. A third instance is refused | connecting to the copy is refused; an `INSERT` there fails |
| FR-1302 | **A change counts only when the copy has it on its disk.** If the copy is silent for 5 s, the writer goes on alone, notes since when, and waits for it again once it has caught up | the writer's database is killed 100 times under load: at the one that took over nothing is missing that was confirmed |
| FR-1303 | `hand-over`: the writer closes its addresses, lets what is running finish (5 s at most), and writes as its last change who writes now. The other one opens when this change has arrived | US1; what is confirmed before and after is one unbroken audit log |
| FR-1304 | Before that it asks whether the copy is up to date, opens the proof with its sealing key, knows all key ids in use, and has a version that fits | one refusal each |
| FR-1305 | `take-over --the-other-is-off`: refuses if the other one answers and works, and offers `hand-over`. Says the age of the copy and that the other may have gone on alone, asks once more, begins a new `epoch` (T23, T36) and writes a backup at once | US3 |
| FR-1306 | **Nobody writes at a start without having asked.** An instance opens only if the other one, or the witness, agrees. If nobody answers it stays closed and says what to do; `idp instance alone` is the word of a person, and holds until the copy is there again. A yes counts once it is known that the copy has no more than this instance; to a silent one it gives 5 s, also after the word of a person | the machine that was switched off comes back while the other is off, too: closed |
| FR-1307 | The higher number wins: every change of the writer raises it, it stands in the database and never goes down. Whoever sees a higher one closes, and so does whoever finds that its copy has more than it has itself | an old snapshot of the machine is started: closed |
| FR-1308 | `follow.sh` makes an instance the copy of the other: for the first time, after a hand-over, after a crash. Always a full copy; the old data becomes an encrypted backup first | the same script in all three cases; 1 GB under 2 min in one house |
| FR-1309 | Neighbouring versions run side by side, whichever is newer. Each release is tried with the tables of the next: the version before starts on them and signs somebody in | a test in CI with the last released image |
| FR-1310 | Both addresses keep their names. The internal name has two addresses; the reverse proxy has two targets | US1 with the kit in Go and in Rust, and through nginx |
| FR-1311 | What runs every minute, the outboxes, backup and journal run at the writer only. After each change of the writer the new one writes a backup at once, since the journal of the other lies on the other machine | one mail, not two |
| FR-1312 | `idp seal rotate` refuses while the copy does not know the new key | |
| FR-1313 | Both ends prove themselves with a key that was exchanged when they were set up; the copy of the database travels over TLS that checks both sides (T54) | another key: refused, in the log and by mail |
| FR-1314 | `idp instance status`, the page *Health* and `/metrics` say: who writes, since when, up to date or since when not, both versions, the witness | US6 |
| FR-1315 | Every hand-over, take-over and time alone is in the audit log of every tenant and goes to all administrators by mail | |
| FR-1316 | An installation with one instance has none of this | US7: the tests of today run unchanged |

### Cut 2

| | Requirement | Accepted when |
|---|---|---|
| FR-1320 | `idp witness`: the same program in a third role, at a third place. It keeps one line in one file: number, who writes, whether the other may take over. It changes it only if the number still fits. It gets no data, no names, no key of idp | its disk and its memory hold nothing else (T52) |
| FR-1321 | Going on alone needs the witness first: it notes that the other may not take over. Taking over needs it as well: it notes the new writer. Whoever comes second is refused | both at the same moment, 10,000 times: one |
| FR-1322 | An instance takes over only if it does not reach the other one **itself** either | a lying witness alone brings no second writer |
| FR-1323 | The writer closes after 10 s without a confirmed change (it makes one itself every 2 s). The other one waits 20 s before it asks, and the witness agrees only if it has not heard from the writer for 15 s | measured with a machine that is paused and goes on |
| FR-1324 | A writer that cannot save for 15 s hands over if it can, and closes if it cannot | full disk; disk that hangs |
| FR-1325 | At most one change by itself in 10 min, and three in a day; then a person | US5.4 |
| FR-1326 | It can be switched off, and is off for as long as `alone` holds | |
| FR-1327 | A new witness is accepted only if both instances see each other; a number that goes down is refused | witness from an old copy: refused |
| FR-1328 | The rules of who may write are a function without clock, network or database, and are tried with 100,000 random courses: lost, late and doubled messages, restarts, pauses, clocks of different speed | never two that can have a change confirmed; always one again when all three are back |

## Threats

New: **T51** two writers at once, **T52** witness taken over, **T53** everything lies twice, **T54** a false copy, **T55** an old state comes back and writes ([threat model](../../docu/threat-model.md#running-it)). Touched: T23, T27, T29, T30, T35, T36.

## Success criteria

- SC-1301: ten hand-overs in ordinary use, none longer than 10 s, none that somebody complained about.
- SC-1302: a new version of idp is rolled out during the day.
- SC-1303: a drill in which the writer's machine is switched off without warning: a program signs somebody in through the other one, and refuses the old one afterwards.
- SC-1304 (cut 2): the same without a person, under 45 s.
- SC-1305: three months after cut 1, the list of outages with what cut 2 would have changed about each. If that is nothing, cut 2 is not built.

## Not here

| | Why |
|---|---|
| A full instance at the edge | hashes, seeds and the sealing key on the machine that is easiest to reach ([more](../../docu/instances.md#what-it-would-mean-to-have-the-hashes-at-the-edge)) |
| Signing in there while the rest is cut off | *later*, if programs there need it for hours: passkeys only, a signing key of its own, a spec of its own |
| Both write | [way 1](../../docu/instances.md#1-both-write-versions-decide) |
| More than two, or a machine that joins and leaves by itself | nobody needs it |
| Proxy, DNS, router twice | belongs to the installation; without them this is worth less ([how they are found](../../docu/instances.md#how-browsers-and-programs-find-the-living-one)) |
| A new major version of PostgreSQL without a pause | the copy must have the same one. Once a year, some minutes: alone, update, copy anew |
| Replacing the backup | a mistake reaches both |
