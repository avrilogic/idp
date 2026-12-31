# Two instances

It began with an idea of Jean, the author: two idps that keep each other up to date. Decided and built on 2026-12-26, [with the witness](#decisions-that-are-jeans);
how to set it up: [deployment](deployment.md#a-second-instance). [Spec](../specs/013-instances/spec.md), [plan](../specs/013-instances/plan.md).

The question: idp runs once. If it fails, nobody signs in anew. How do two of them run, so that one can fail?

## In short

- **Two full instances, but only one writes.** The other has everything, up to the last confirmed change, and takes its place: by command in seconds, by itself in half a minute.
- **Not both at once.** Versions and "the later one wins" work for names and photos. They do not work for what idp is there for: suspending, codes that count once, names that exist once. The systems nearest
  to the idea say so themselves ([below](#what-others-do)).
- **Both instances stand on machines that are trusted alike.** At a third place, which may be easier to reach, there is at most a **witness**: a small program that knows which of the two may write, and nothing else. No hashes, no keys, no names.
- **It is not the first thing to do.** idp is away because of planned work and because of neighbours on its machine more often than because something breaks. Three cheap things help more and come first
  ([below](#what-comes-first)).

## What really fails

In general, for a few machines that somebody looks after beside other work:

| What happens | How often | What helps |
|---|---|---|
| A new version, a restart of machine or host | **most often** | handing over before it, not afterwards |
| The machine lives but cannot work: disk full, another program takes all the disk's time | seldom, and the nastiest: everything looks alive | room, no loud neighbours; an instance that notices it cannot write, and gives up |
| The line between the machines and the internet is cut | some minutes, now and then | nothing on this side of it. Whoever is outside cannot reach the services here either |
| The machine is dead: disk, board, hypervisor | hardly ever, but then for hours or days | the second instance |
| Data destroyed: by a mistake, a bug, a thief | hardly ever | **only the backup.** A second instance has the mistake a millisecond later |

Two conclusions. A second instance is worth most on the days when somebody works on the machines, and that is a matter of a command. And it replaces no backup.

## The ways compared

| | 0: today | 1: both write, versions decide | 2: one writes, the other takes over | 3: the second signs people in from a copy, but changes nothing |
|---|---|---|---|---|
| In a word | restore the backup by hand | Jean's idea | **recommended** | a middle way |
| Planned work | seconds to minutes away | nobody notices | under 10 s | sign-in goes on, changes wait |
| The writer's machine dies | by hand, as fast as somebody does it. Everybody signs in anew; passwords and passkeys of the day are lost | nobody notices | by command: as soon as somebody gives it. By itself: under a minute. Nothing confirmed is lost | sign-in goes on, changes wait for a person |
| Both cut off from each other | – | both go on and grow apart | one goes on, at most | both go on, one with old data |
| How long a cut-off instance lets somebody in who was suspended elsewhere | – | without a limit for ever; with one as in 3 | **10 s** with the witness; by command 0, if the other one was really switched off | as long as we allow, 24 h with [D4](design.md#decisions-that-are-jeans) |
| A code used at both | – | counts twice | cannot happen | counts twice while cut off |
| Two people get the same name | – | both have it, or both lose it | cannot happen | cannot happen |
| Suspended here, renamed there | – | can end as "active" | cannot happen | cannot happen |
| Audit log | one | two, never one again | one | two |
| Hashes and sealing key lie | at one place | at every place | at two places that count the same | at both, or passkeys only |
| Our own code | none | the largest part of idp: a rule for each of 37 tables, exchange, clocks, marks of what was deleted | small: who may write. PostgreSQL does the copying | medium: a store of its own for what signing in writes, and the way back for it |
| If we make a mistake there | – | wrong rights, noticed late | two writers, or nobody. Of the two only "nobody" is noticed at once | sessions that nobody ends |
| Who does it so | – | Active Directory, FreeIPA, Kanidm | Keycloak, authentik, Zitadel, Authelia | Active Directory's read-only controllers |

### 1: both write, versions decide

The idea is good, and not new. **Active Directory decides by exactly this rule**: the higher version, then the later time, then any, but everywhere the same ([MS-DRSR 5.11](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-drsr/2973bb80-c8ed-450d-a981-59639e09820b)).
It needs no hash tree and no chain, as Jean says. For a name or a photo it is all that is needed.

It breaks where the question is not "which value is right" but "is this *still* allowed":

- **Taking away loses.** Ada is suspended at one instance, version 8. At the other, which is cut off, she changes name and photo, versions 8 and 9. The higher version wins, and she is active again. The rule has done what it should.
- **The thief wins.** The owner changes the password once at one instance, the thief twice at the other. The later time does not help: the version comes first.
- **Once becomes twice.** A recovery code, a code from the app, an authorization code: each instance sees it for the first time. No rule repairs that afterwards. The person is in.
- **One name, two owners.** Both instances give away `ada` in the same minute. That this cannot work without asking somebody is proved, not a matter of skill
  ([Bailis and others](https://ar5iv.labs.arxiv.org/html/1402.2237), table 2).

For each of these there is an answer. All of them together are the answer of the directories, and it is no longer a simple idea: Active Directory has versions **and** five roles that only one machine holds at a time,
because some conflicts are better prevented than solved ([FSMO](https://learn.microsoft.com/en-us/troubleshoot/windows-server/active-directory/fsmo-roles)). **And** a fast way of its own for lockouts, **and** passwords that go to one machine first ([replication](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-server-2003/cc772726(v=ws.10))).

Kanidm is the closest relative: also Rust, also small, also versions with the time of the change. After three years its replication supports [two nodes at most, both of the same version](https://kanidm.github.io/kanidm/stable/support.html), and its
handbook [advises](https://github.com/kanidm/kanidm/blob/master/book/src/repl/readme.md) to keep each person at one of the two, or to use one and hold the other ready. **That is nearly way 2, at the price of way 1.**

edgegate, the author's reverse proxy, does it, too, and rightly: it must work on every node by itself, and its records are settings. "Later wins" was the small part there; to keep
one node safe from another was the large one. idp would begin with that one.

### 2: one writes, the other takes over

```mermaid
flowchart LR
    subgraph a [machine 1]
        IA[idp<br/><b>writes</b>, answers] --> DA[(PostgreSQL)]
    end
    subgraph b [machine 2, another host]
        IB[idp<br/>waits, answers nobody] --> DB[(PostgreSQL<br/>copy)]
    end
    W[witness, a third place<br/>one line: who writes]
    P[reverse proxies,<br/>programs] --> IA
    P -. "refused, until it writes" .-> IB
    DA -- "every change, before it counts" --> DB
    IA <-- alive? --> IB
    IA -. cut 2 .-> W
    IB -. cut 2 .-> W
```

- **A change counts when both have it.** PostgreSQL waits with the answer until the copy has it on disk ([synchronous replication](https://www.postgresql.org/docs/19/warm-standby.html)). That costs the way there and back and one more disk; in one house hardly anything. So nothing that
  somebody was told is ever lost, and that includes "suspended". Keycloak demands the same, and names the reason: otherwise people sign in with their old password after a failure
  ([Keycloak](https://www.keycloak.org/high-availability/multi-cluster-v2/concepts)).
- **Handing over is the last change.** The writer closes its doors and writes one more line: "now the other one". As soon as that line has arrived, the other has everything there ever was, and opens. No clock and no comparison is needed.
- **All the hard questions disappear**, because there is still one database: names, codes, counters, signing keys, one log, events with numbers. Not one of the 37 tables gets a rule.
- **One question remains: who writes?** With two machines nobody can tell "the other one is dead" from "I am cut off". So either a person says it (cut 1), or a third voice does (cut 2). With three places, two always agree or nobody writes.

**What the third place must not be.** The usual tools are good, but they trust it with too much:

| Tool | Fits? |
|---|---|
| [Patroni](https://patroni.github.io/latest/) 5.0 | the standard, knows PostgreSQL 19. Needs a store (etcd) with [members at three places](https://patroni.github.io/latest/ha_multi_dc.html). In this store lie settings that Patroni [applies on every database machine](https://patroni.github.io/latest/dynamic_configuration.html), access rules of PostgreSQL among them. So a member of it at a place that is easier to reach could open the databases (our conclusion, not tried). And five more programs to look after |
| [pg_auto_failover](https://github.com/hapostgres/pg_auto_failover) 2.2 | the right shape: one monitor, two databases. It names PostgreSQL 13 to 18, not 19. The monitor says which nodes there are, and access rules are [written accordingly](https://pg-auto-failover.readthedocs.io/en/main/ref/pg_autoctl_create_postgres.html) unless that is switched off |
| [repmgr](https://www.repmgr.org/docs/current/) 5.5 | what stops the old writer is [a script of one's own](https://www.repmgr.org/docs/current/repmgrd-primary-child-disconnection.html) |

Our witness knows one line, "instance 1 writes, number 7, 2 may take over", and changes it if the number still fits. Whoever takes it over can refuse. Or it can allow both at once, but an instance also has to
find the other one dead by itself. No command, no data, no key goes there.

The number is a time in milliseconds, at least one more than the last. So the word of a person (`idp instance alone`, `take-over`) is above everything that came before, also above what a lost database had. And a number alone does not make a writer:
an instance that comes back from **an old snapshot** has the right number, but its copy has more than it has itself. It says so and stays closed; what the copy has counts.
Until that is compared, it does nothing: it does not open, and it tells the witness nothing. A yes of the copy that arrives while an instance still looks at its own database
does not count yet, and one that hears nothing gives the copy five seconds to answer. That also holds when a person has said `idp instance alone`.

### 3: the second signs people in from a copy

It sounds like the best of both, and needs no third voice. But **signing in writes**: the attempt, the session, the failed tries, the code, the log. So the second instance needs a store of its own beside the copy, a rule for each table whether it
belongs to the copy or to the store, and a way home for sessions and log. Kanidm has no copy that only reads, and [names this reason](https://github.com/kanidm/kanidm/issues/3373): the sessions must flow back.

In exchange one gets signing in, but not suspending, no new password, no new passkey. If the other one can take over completely within a minute, that is less for more work. It becomes right only when **people on both sides of a cut** need to
sign in for hours. Then it should stand on the other side of the cut, know passkeys only (public keys, worth nothing to a thief), and sign with a key of its own that only the programs there accept. That is written down here so that nobody has to think it up again; it is
[not planned](../specs/013-instances/spec.md#not-here).

### And the rest

| | Why not |
|---|---|
| PostgreSQL in both directions (logical replication) | way 1 with less control. If both sides give away the same name, [the exchange stops](https://www.postgresql.org/docs/19/logical-replication-conflicts.html) until somebody repairs it by hand, and what arrives [passes by](https://www.postgresql.org/docs/19/logical-replication-architecture.html) ordinary triggers and foreign keys. With us they carry "out means out". Amazon's own version begins its advice with "[write to only one node](https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/Appendix.PostgreSQL.CommonDBATasks.pgactive.actact.replication.html)" |
| Raft inside idp ([hiqlite](https://github.com/sebadob/hiqlite), as in Rauthy) | clean, and one binary. But [three voters](https://raw.githubusercontent.com/sebadob/hiqlite/main/docs/topology.md) are three full copies, so one of them at the third place; two survive nothing. And away from PostgreSQL, whose row level security keeps the tenants apart |
| SQLite copies | [LiteFS](https://github.com/superfly/litefs/releases) was archived on 2026-12-16; [Litestream](https://litestream.io/guides/vfs/) is a good backup, not a second instance |
| A signed chain per person | [outposts](outposts.md#why-not-a-ledger-per-user) |

## Table by table

What "the later one wins" would mean for each kind. This is the reason for the recommendation, so it stands here in full; it was read from the migrations up to 0013.

| Kind | Where | Later wins? |
|---|---|---|
| Plain facts | `accounts.name`, `photos`, `groups.name`, `clients` (name, icon), `tenants` settings, `catalogues` | **yes** |
| Taking away | `accounts.state`, `is_admin`, removed `passkeys`, `upstream_links`, `addresses`, `client_secrets`, `client_access`, `group_members`, `grants.taken_at`, ended `sessions` and `service_sessions` | **never.** Taking away wins, whatever the clock says; giving back is a new act. That needs lasting marks, and today these rows are deleted |
| Password | `accounts.password` | alone yes. But a change also ends sessions, codes and links, so it is more than one column. And no older one may come back after a reset |
| Works once | `codes`, `requests`, `mail_codes`, `accounts.recovery`, `accounts.app_step`, `seen_assertions`, `attempts`, `invitations` | **never.** It needs one place that decides. For codes from the app the standard says so: [never accept one twice](https://www.rfc-editor.org/rfc/rfc6238.txt) |
| Exists once | `addresses.email`, `usernames`, `groups.name` in a tenant, `passkeys.credential_id`, `upstream_links` by subject, `tenant_hosts` | **never.** Kanidm makes [both sides a conflict](https://github.com/kanidm/kanidm/blob/master/server/lib/src/plugins/attrunique.rs): then nobody has the name |
| Counts against guessing | `failures`, `accounts.failures_in_a_row`, `known_browsers`, `mail_codes.tries` | no. Each instance counts for itself, so one guesses twice as often. FreeIPA [lives with it](https://www.freeipa.org/page/V4/Replicated_lockout) |
| One does it | `signing_keys`, `installation` (`epoch`, internal CA), `tenants.rights_state`, `bundles`, the outboxes `mails` (with `mail_turns`) and `logouts`, the mail of the day, all that runs every minute | **never.** Two would send mails twice and make two next keys |
| Log | `audit`, `audit_seals` | it cannot be merged: the entries are numbered and sealed one after the other. Two logs, for ever |

With way 2 this table has no consequence. That is its whole charm.

## What it would mean to have the hashes at the edge

Many have a small server at the edge, reachable from everywhere, that passes connections on to machines behind it. If it holds a certificate for idp's name, or can get one, whoever takes it over can show a false page and read what is typed from that day on ([T30](threat-model.md#running-it)). With a full instance there, the same thief would have at once, quietly, and for people who do not sign in at all:

| | |
|---|---|
| Password hashes **and** the sealing key | they guess at leisure, wherever they like. The two must never lie in one place *that is easy to reach*; an instance that is to start by itself has both |
| Seeds of all authenticator apps | in the clear. The second factor is gone for everybody |
| Signing keys | tokens for anybody at every program |
| The key of idp's internal CA | the protection of the internal address (T30) is gone |
| With way 1 also: the right to write | they make themselves administrator, and it reaches the other instance as a proper change |

So the whole would be as safe as its least safe machine. Whether it is worth that: an instance there helps the programs that run there, during the minutes in which the rest is cut off. Their own sessions go on during that time anyway.
**No.** Active Directory answers the same question the same way: a controller at an unsafe place [keeps no passwords](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-server-2008-R2-and-2008/cc730883(v=ws.10)) unless somebody allows it.

## How browsers and programs find the living one

No name changes, nobody waits for DNS. Each name leads to both; **only the writer listens**, the other one refuses the connection, and a refused connection is answered at once.

| Who | Way | Then |
|---|---|---|
| Browsers, finished software | the reverse proxy knows both as targets | it leaves out whoever refuses. A request that was already sent is not sent a second time ([nginx](https://nginx.org/en/docs/http/ngx_http_proxy_module.html#proxy_next_upstream)): the person presses the button again |
| Programs at the internal address | the internal name has **two addresses**. A proxy cannot stand there, since idp ends TLS itself | [Go](https://pkg.go.dev/net#Dialer) and [Rust](https://docs.rs/hyper-util/latest/hyper_util/client/legacy/connect/struct.HttpConnector.html) try one after the other by themselves. If a machine is dead and does not even refuse, that costs their time limit once |
| Browsers without a proxy in between | not the usual case. Two addresses would work, but how fast depends on the browser ([APNIC](https://blog.apnic.net/2025/10/07/analysing-the-state-of-happy-eyeballs-implementations/)) | |

Proxy, DNS and the router have to survive the failure as well. Otherwise the second instance is alive and nobody finds it. Where one of them runs on the host that fails, that is the larger gap.

## How long somebody still gets in

| Who is cut off | What goes on | How long |
|---|---|---|
| The writer, from the copy and from the witness (cut 2) | nothing can be confirmed any more, so no sign-in and no change. Questions like "is this session valid?" it answers from what it has, then it closes | **10 s** |
| The writer, from the copy, without a witness (cut 1) | it goes on alone, and rightly: nobody else writes. That stays true only if a person switches it off before the other one takes over, and that is why the command is called `--the-other-is-off` | – |
| The copy | it never answered anybody | 0 |
| A program from idp, with a session of its own | as decided in [D4](design.md#decisions-that-are-jeans) | 24 h; 15 min for what is sensitive; finished software until its own session ends |

## What comes first

These need no second instance, help more per hour of work, and stay right whatever is decided.

1. **A copy of the backup on another host.** Two instances protect against a dead machine; if the backups lie on the same host, a dead host means that all accounts are gone.
2. **No builds on idp's machine, and an alarm for its disk.** Neighbours that take the disk's time or its room disturb idp sooner than anything breaks.
3. **A restore, tried** on the machine that would later carry the second instance. It is the way back until then, and stays it for destroyed data.

## What others do

| | Taken | Not taken, and what they report |
|---|---|---|
| [Keycloak](https://www.keycloak.org/high-availability/multi-cluster-v2/introduction) 26.8 | one database that confirms at two places before it answers; everything that counts once lies in it | two sites have [no majority](https://www.keycloak.org/high-availability/multi-cluster/deploy-aws-accelerator-fencing-lambda): something third fences one off, and coming back is done by hand |
| [authentik](https://docs.goauthentik.io/install-config/high-availability/), [Zitadel](https://zitadel.com/docs/support/advisory/a10015), [Authelia](https://www.authelia.com/overview/authorization/statelessness/) | the same: many servers, one database with one writer. Zitadel gave up its distributed database for PostgreSQL in 2025 | |
| [Kanidm](https://github.com/kanidm/kanidm/blob/master/book/src/developers/designs/replication_design_and_notes.md) 1.12 | a node that was away too long is shut out and copied anew. When sessions meet, [the ended one wins](https://github.com/kanidm/kanidm/blob/master/server/lib/src/value.rs): this is what way 1 would need everywhere | by default the newer value replaces the older one whole. Failed tries are counted per node |
| [Active Directory](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-server-2003/cc772726(v=ws.10)) | single roles for what exists once | a restored machine that uses its numbers again [fails silently](https://learn.microsoft.com/en-us/troubleshoot/windows-server/active-directory/detect-and-recover-from-usn-rollback); one that was away too long [brings back what was deleted](https://learn.microsoft.com/en-us/troubleshoot/windows-server/active-directory/information-lingering-objects) |
| [FreeIPA](https://www.freeipa.org/page/V4/Replicated_lockout) | | lockouts are local, so guessing goes on at the next server; [conflict entries](https://www.port389.org/docs/389ds/design/managing-repl-conflict-entries.html) that somebody has to clean up |
| [Matrix](https://matrix.org/blog/2025/08/project-hydra-improving-state-res/) | | merging rights without a decider could give back old rights with no act that did it; repaired in 2025 |
| [Hybrid logical clocks](https://muratbuffalo.blogspot.com/2014/07/hybrid-logical-clocks.html), [CRDTs](https://crdt.tech/glossary) | sets in which taking away wins: right for the second row [above](#table-by-table) | they order what depends on each other. Of two changes that know nothing of each other one is still lost |

Of all that were looked at, only the directories merge what several writers did. Those whose work is signing people in put one consistent store underneath.

## Threats

In the [threat model](threat-model.md#running-it): **T51** two writers at once, **T52** the witness taken over, **T53** everything lies twice, **T54** a false copy, **T55** an old state comes back and writes. Touched as well: T23, T27, T29, T30, T35, T36.

## Decisions that are Jean's

Jean decided on 2026-12-26 to build it all in one go, with the witness at a third place, as recommended here; N3 and N6 without the waiting in between.

| # | Question | Decision | Hard to change later? |
|---|---|---|---|
| N1 | Do both write, or one? | **One, and the other takes over** (way 2) | yes, from one to both; the other way round no |
| N2 | Where does the second one stand? | **On another host, trusted as much as the first.** No full instance on a machine that is easier to reach | no |
| N3 | By itself, or by command? | **Both**, built together | no |
| N4 | May the witness stand on a machine that is easier to reach? | **Yes.** It knows one line, and whoever takes it over can, by that alone, only refuse | no |
| N5 | If two of the three are gone: stay closed until a person says so? | **Yes.** Better nobody for an hour than two that write. It is the rule of the constitution: what cannot be decided is a no | no |
| N6 | When? | **now**, before the outposts (005): with those, more depends on idp | no |
| N7 | A third role of the program, `witness`, in the constitution (only with cut 2) | **Yes**, version 1.3.0, together with "one writer *at a time*" | no |

## Tried

- The database user of idp raises the copy and switches the waiting with single rights, without superuser.
- `kill -9` of the writing database under load, 100 times, 436,079 confirmed changes: none was missing.
- A closed port behind Docker: refused in 10 ms from another machine. **From the same machine it is taken and dropped** ([what follows](deployment.md#a-second-instance)). A machine that is gone costs the time limit of whoever asks.
- Nine courses from end to end, with real processes, cut lines, a paused machine and an old snapshot of the writer (`scripts/two`), and 100,000 random ones of the rules alone; 20,000 more with a witness that says what it likes.

## Not verified

- That a member of Patroni's store could open the database is concluded from its documentation. Nobody tried it.
- The pages of others were read by helpers and summarised; the links lead to the source.
