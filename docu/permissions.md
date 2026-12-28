# Permissions

What somebody may do inside a program, given in one place for all of them. An add-on for each program: one without a manifest stays at what exists
today, "may use it or may not".

Planned again on 2026-12-25 after [research](permissions-research.md). **The roles (cut A) and the rules (cut B) are built** ([what came out differently](#built-differently)); things and idp itself are not. How a
program takes part: [programs](programs.md#roles-given-at-idp). Spec and plan: [004](../specs/004-permissions/spec.md). What Jean, the author, decided stands [at the end](#decisions-that-are-jeans).

## The model on one page

```mermaid
flowchart LR
    M["<b>manifest</b><br/>the program says what<br/>can be done there"] --> R["<b>role</b><br/>names actions,<br/>one by one"]
    R --> G["<b>grant</b><br/>family is Editor<br/>in Field Notes, until June"]
    G --> Q{check}
    U["<b>rule</b><br/>nobody manages anything<br/>unless from home"] --> Q
    O["the program's own rules<br/>'only one's own notes'"] --> Q
    Q --> Y["yes, or no with a reason"]
```

| Word | Means | Who writes it |
|---|---|---|
| **action** | one thing that can be done: `page.edit`. It has a **level**: `read`, `change` or `manage` | the program |
| **role** | a named list of actions | the program, or an administrator (*own role*) |
| **grant** | gives a role to a person, a group, everybody who may use the program, or [another program](#programs-in-the-copy); for the whole program or one thing in it; with an end and a reason if wanted | an administrator |
| **rule** | takes away: for these actions, unless these conditions are met. For one program or for all | an administrator |
| **thing** | something inside a program that a grant can be limited to: a notebook, an organisation | the program |

Six sentences carry it:

1. **Nothing said means no.** Also for a missing record, a damaged one, and one that is too old.
2. **Roles allow, rules only take away.** There is no deny among the roles, and no allow among the rules. So the order never matters, and a rule
   cannot be lifted by a role.
3. **A role names, a rule may describe.** A role lists its actions one by one, so a new action is in no role until somebody writes it there. A rule may say
   "everything that manages", so a new action is under it from its first day. AWS has it the other way round in most policies, and that is where its
   rights grow by themselves.
4. **It is a closed form, no language.** The conditions are a [short list](#rules). Therefore every question has an exact answer by trying all cases:
   may I, why not, who may, which ones, who gains by this change.
5. **Every answer has a reason**, and every change shows before saving who gains and who loses.
6. **The program decides, idp says by what.** A copy of the rights lies in the program. It goes on when idp is away, and says no when the copy is too old.

### What stays in the program

- **Whose it is.** "Everybody sees their own designs" is a rule of the program; its store goes on filtering by the actor (constitution, II.5).
- **Relations that are product data:** who is in which organisation of an inbox for reports, what a connection in a mail program may send. One of them can become a thing
  with roles later ([cut C](#in-which-order)).
- **State and sums:** "a delivered notice cannot be edited", "at most so much a day".

Something is allowed if idp's part says yes **and** the program's own rules do. idp's part replaces `is_admin`, `operator` and the like.

## The manifest

A YAML file in the program's repository, built into its binary, sent to idp at every start. Rules:
[manifest.schema.json](../specs/004-permissions/contracts/manifest.schema.json). A whole example: [example.manifest.yaml](../specs/004-permissions/contracts/example.manifest.yaml).

```yaml
manifest: 1
software: field_notes
version: 12
title: Field Notes

actions:
  page.read:      { title: Read pages, level: read }
  page.edit:      { title: Write pages, level: change }
  people.manage:  { title: Manage people, level: manage, person_only: true }
  backup.export:  { title: Export everything, level: read, proof: again }

roles:
  reader: { title: Reader, actions: [page.read], everyone: true }
  editor: { title: Editor, includes: [reader], actions: [page.edit] }
  admin:  { title: Administrator, includes: [editor], actions: [people.manage, backup.export] }
```

| Part | Says |
|---|---|
| `software` | which software this is. **Not** which program at idp: that is told by the key it proves itself with. So two installations of the same software are two programs, and nobody has to agree on names beforehand. Once accepted, it must stay the same |
| `version` | goes up with every change of the file |
| `actions` | `<thing>.<verb>` with a `title` and a `level`. If wanted a `help`; `proof: again` (signed in within the last 15 min) or `proof: second_factor`; `person_only`: never by a key, an agent or a program |
| `roles` | names of actions; `includes` other roles; `everyone`: whoever may use the program has it |
| `things` | *cut C*: kinds of things a grant can be limited to, and what each lies in. An action then says with `on` which kinds it is for; without `on` it is for the whole program |
| `renamed` | old action → new action. Own roles, rules and keys take it along once, with the first manifest that says so |

**The level is required**, because it is what lets one sentence speak about programs that know nothing of each other. The test is one question: *if the wrong person
did this once, what would it be?* They saw something: `read`. Something is different, but nobody has more rights and nothing is in danger: `change`. Others get rights, secrets or money
move, or the whole thing can break: `manage`. A dangerous reading (an export of everything) stays `read` and gets a `proof`.

Checked beyond the schema: every name exists; no circles in `includes` and `in`; an action with `proof` or `person_only`, or of the level
`manage`, is in no `everyone` role; the program is the one whose key sent it. Unknown fields are refused: a mistyped `person_only` must not pass silently. **There are no patterns.**

What real programs would write was tried on paper first. What came out of it stands
[below](#tried-on-paper).

### When it changes

```mermaid
flowchart TD
    N[program starts, sends version 13] --> S{"is 13 higher than<br/>the accepted one?"}
    S -- "same, same content" --> F[nothing to do]
    S -- "same, other content" --> X["refused, error in<br/>the program's log"]
    S -- lower --> O["an older image runs again:<br/>nothing changes"]
    S -- higher --> D{does somebody<br/>get more?}
    D -- no --> OK[counts at once]
    D -- yes --> W["waits. An administrator sees<br/>who would get what.<br/>Version 12 goes on"]
```

"Does somebody get more?" is computed from who may do what before and after, person by person, never read out of the text. It is a yes as well when a safeguard gets
weaker for somebody who has the action: `proof` or `person_only` goes, the level is no longer `manage` (rules would miss it), a kind of thing loses what it lies in,
or `renamed` leads to an action that existed before. GitHub Apps do it the same way. The first manifest is no special case: before it, nobody had anything.

This is what keeps a compromised program from making itself interesting: it can describe actions, but not hand them out.

**An action is missing in the new version.** It is *retired*: the roles that had it keep the entry, nobody asks for it any more, and if an older image comes
back, it works as before. After 90 days it is gone for good. That is different from a role that no longer lists an action which still exists: that is a
decision, and counts at once.

## Rules

A rule is one sentence: **who**, **what**, **where**, and **unless**.

> *Everybody* may *manage* in *all programs* only *from Home, or with a passkey*.

| Part | Choices |
|---|---|
| who | everybody · groups · people · keys, agents and programs |
| what | everything · everything that manages · that changes or manages · chosen actions (then for one program only) |
| where | all programs · chosen ones |
| unless one of these is met | from a named network · signed in with a second factor · signed in with a passkey · signed in within the last 15 min · *none: never* |

- A condition is always said positively, and what is not known is not met. "Unless from home" with an unknown address means: the rule applies. In AWS a missing value
  makes a negated condition true, and that opens doors.
- Several conditions in one rule: one is enough. Several rules: each must be satisfied. More is not needed for anything we found.
- If signing in again would satisfy the rule, the answer is not "no" but "prove it once more", and the program sends the browser to idp and back to the same
  place ([step-up](accounts.md#step-up-once-more-for-what-matters)). `proof` in a manifest is the same thing said by the program.
- No exceptions ("everybody except Bob") and no times of day. An exception is a grant with an end and a reason, or another group.
- **The line:** when the first condition turns up that needs *and* inside *or*, or a comparison between two values of a request, this form is not extended.
  Then Cedar takes its place ([why](permissions-research.md#cedar-weighed-again)).

A named network ("Home") is a name and a list of address ranges, kept under *Rules*. It is only as true as the client address the program sees. Behind a proxy a program easily takes the
address of the proxy for that of the person, and then everybody is at home. So **a network counts in a program only after an administrator has said, on the program's page, that it knows where people are.**
The program says for itself whether it passes addresses on, and the page shows that beside the switch; but a program cannot switch it on. Until then the condition is left out of what the program gets, as
if everybody were elsewhere, and the pages say so.

## Where it is decided

In the program, by `idp-kit`, with a copy.

| | In the program, with a copy | Asking idp each time |
|---|---|---|
| Cost of a decision | microseconds | a network call, for lists many |
| idp away | goes on for the agreed time | everything stops |
| Knows the thing | yes, it has just loaded it | would have to send it along |
| How old | about 2 s when connected | never old |

A program without a kit can ask over the network for each decision ([AuthZEN](agents.md#for-a-program-without-the-kit), whose question has the same four parts).

**The copy is a state, not an event.** The program asks: "I have version 118 of epoch 4, is there something newer?" idp answers at once if there is, else it
waits up to 25 seconds. That is all, and it is why permissions do not have to wait for the event stream of [002](../specs/002-confirmed-sign-in/spec.md).

```mermaid
sequenceDiagram
    participant A as Administrator
    participant I as idp
    participant K as idp-kit in the program
    K->>I: have 4.118, wait 25 s (proves itself with its key)
    A->>I: Bob is no longer Editor
    I->>I: who may do what now? differs: 4.119
    I-->>K: bundle 4.119
    K->>K: higher than what I have: keep it, on disk too
    K->>I: have 4.119, wait 25 s
    Note over A,K: the page shows: arrived at Field Notes
```

- **In the bundle:** the accepted roles with their actions and levels; for each person who may use the program its `sub` and its grants; the rules that concern this program, with groups
  already resolved to people; who can help; the freshness limits. Not in it: names, addresses, groups, other programs.
  [Form and example](../specs/004-permissions/contracts/http.md).
- **Never back:** `epoch` is set when idp is set up or restored, the version counts up. A program never takes a lower pair than it had. A correctly
  signed old record is a way to bring removed rights back.
- **Not signed, for now.** It is fetched with the program's own key at idp's [internal address](programs.md), whose certificate comes from idp's own CA. A signature is needed on the day
  somebody passes a bundle on: an outpost, or a second instance.
- **Too old:** nothing heard from idp for 15 min: nothing that manages. For 24 h: nothing at all ([D4](design.md#decisions-that-are-jeans)).
- **Suspended and removed people** are not in the bundle, so they lose their rights within seconds, although their session at the program may still exist until 002.
- **Somebody new** signs in and is not in the copy yet: the kit fetches at once instead of waiting.

### Keys in the copy

[Keys and agents](accounts.md#machines-and-agents) travel in the same bundle, in **format 2**: for each key whose owner may use the program its id, name, end, the hash of its secret, and the names of
the actions it was made for. [Form](../specs/006-machines-and-agents/contracts/http.md#in-the-bundle-format-2).

- A kit says what it can read (`reads=2`). Whoever asks with `reads=1` gets the same bundle as ever, byte for byte, and people cannot choose that program for a key: it would not know it.
- **A key is made, changed or ended: the program has it within two seconds**, over the same question that waits.
- **It is as fresh as the rights.** Away from idp for too long, a key can do no more than a person: nothing that manages after 15 min, nothing at all after a day.
- `actions` is worked out by idp. So *look* also covers what a new version of the program brings of that level, and the kit needs no word for levels of keys.
  **An action that a new version lowers from *change* to *read* counts at once for keys that may only look**, without a question to their owners: whoever writes the manifest says what looking is.
- An action that gets another name (`renamed`) keeps its place in keys, too.
- The version counts for both formats together. A kit that has just learned format 2 and has a bundle of format 1 on its disk must ask **without `have`**, or it hears "nothing newer" and never gets the keys.
- With the next question the kit says which keys were used (`used=`). The page of the owner shows it as *last used*.

### Programs in the copy

A program can have a role in another one, for what it does by itself: *Digest* writes a summary every night and is Reader in *Field Notes* for it. **No secret is carried, and idp is not asked when they
speak with each other.** Spec and decisions: [016](../specs/016-service-identity/spec.md).

```mermaid
sequenceDiagram
    participant A as Administrator
    participant I as idp
    participant F as Field Notes
    participant D as Digest
    A->>I: Digest is Reader in Field Notes
    I-->>F: bundle: Digest, its public key, Reader
    D->>F: a call, signed: I am Digest, for Field Notes, now
    F->>F: its key? for me? first time? may a Reader do this?
    F-->>D: the pages
```

The role travels in the bundle in **format 3**, with the public key that the program has at idp anyway. The program that calls signs a proof for each call, for this one program and one minute.
[Form of both](../specs/016-service-identity/contracts/http.md).

- **A program has what was given to it by name, and nothing else**: nothing that everybody has, no groups. `person_only` and whatever asks for a sign-in are a no.
- Rules for everybody and those for *keys, agents and programs* hold for it. A network can be met, a way of signing in never.
- It needs a key of its own, so it is [connected with a line](pairing.md); the other one has to say that it lets programs in, for otherwise a role would do nothing. *Give a role* says which of the two is missing.
- **Whoever may use Digest may see there what it reads in Field Notes.** idp cannot know what Digest shows to whom; the page says so before the role is given.
- It ends within two seconds when the role is taken, or the program removed. *Connect anew* takes the roles along, and the page names them before.
- Its page says what it may do elsewhere, and when it last did.
- What a role cannot say is **with whose data**. The program that is called decides that itself, and until it has, the answer is: with nobody's.

### One question, one answer

```text
check(who, action, thing, circumstances) → yes(by which grant)
                                         | needs(again | second factor)
                                         | no(reason)
```

| | Step | If not |
|---|---|---|
| 0 | the copy is fresh enough for this level | no: *away* |
| 1 | the action exists and is not retired | no: *unknown* |
| 2 | the person may use the program at all; a program: has a role in it | no: *not let in* |
| 3 | `person_only`: it is a person, no key, no agent and no program | no: *person only* |
| 4 | the key's own list has the action | no: *key* |
| 5 | a grant that has not ended has a role with this action, for this thing or something it lies in | no: *missing* |
| 6 | every rule that fits is satisfied | *needs*, or no: *rule* |
| 7 | `proof` is satisfied | *needs*; for a key or a program no: *proof* |

A mistake in the program (an unknown action, a thing without what it lies in) is a no as well and an error in its log. There are two more questions, because
services need them: `who(action)` ("who may answer this? send them a mail") and `which(who, action)` ("all, or these things") to filter a list.

The evaluator is small, about 150 lines in each language, and exists **once** in Rust: idp's own pages use the same crate as the programs. Go has a second one. One
[file of cases](../specs/004-permissions/contracts/cases.json) is run by both, and the kit's tests ask Cedar for a second opinion on the same cases and on random ones.

## "Why not?"

- **To the person:** "This needs *Write pages*. Ada can give it to you." Not more: which rule or network it was could help an attacker.
- **To the administrator:** the page [*Why not?*](#why-not-1). Every step with "fits" or "does not", and what would have to change.
- **In the program's log:** person, action, thing, reason, grant or rule by its id, version of the bundle.

## One role at a time

**Decided on 2026-12-26**, Jean's idea of the same day: whoever has several roles in a program can switch between them there. A developer sees
the program as a viewer and as an administrator, side by side; somebody with two duties sees only what belongs to the one they are doing.

**It only narrows.** Without a choice all roles count together, as today. With one, the program answers as if that role were the only one given:

```text
yes, with "Viewer" chosen  =  Viewer contains the action (or a role that everyone has)
                              and a grant of theirs is Viewer, or contains all of Viewer
                              and every rule and proof is satisfied, as always
```

So nobody becomes anything they are not, and a test on random cases can say so: whatever is a yes with a choice is a yes without.

| Question | Answer | Why |
|---|---|---|
| Which roles are offered | their own, and those that lie wholly inside one of their own | an administrator can look at *Viewer* without anybody giving it to them first. With one to choose from, there is no entry in the menu |
| Where it is kept | with the session, in the program | the next browser is not surprised, and two of them show two roles beside each other. idp has nothing to do with it |
| Who decides | the guard of the kit, on the server | hiding buttons would only look like a viewer; so also the calls answer as they would to one |
| How they notice | a line at the top as long as a role is chosen: *You are using Field Notes as Viewer*, with a way back. A refusal says that another role of theirs has it | else they look for a mistake in their rights |
| Chosen role is taken away | only what everyone has is left, until they choose again | never more by losing something |
| Keys and agents | not touched by it: they are made at idp, not here | each has its own list |
| The log | names the chosen role | else nobody understands a no in it |

**It protects nothing.** Whoever has the session can switch back. If going up is to cost something, that is a rule: *nobody manages, unless signed in with a passkey within the last
15 minutes*.

**What it takes.** Kit: the choice in the question, the list of roles to choose from, cases for both languages. Program: a column at the session, one call, the entry in the user menu
and the line. idp: nothing for the roles of a manifest, whose titles the program knows. For the names of [own roles](#program-roles) the bundle needs one field more, and that is a new
format, because a kit refuses what it does not know.

First one program, then the template, so that every new program has it.

## Who may give rights

Today every administrator of idp may, and only they. What is new: **more right than before needs a touch, whichever way it comes.** AWS lists dozens of ways to get
rights without "giving" them. Here there are few, and one function stands in front of all:

```text
gains(rights before, rights after) → who gets which action, where, by what
```

| Way | Today | Then |
|---|---|---|
| give a role, change an own role, accept a manifest | | weighed |
| put somebody into a group | no touch needed | weighed |
| invite somebody into a group | no touch needed | weighed |
| let everybody or a group into a program | no touch needed | weighed: `everyone` roles come along |
| change or remove a rule, widen a network | | weighed: taking away a fence is giving |

If anybody gains an action that *manages*, or loses a safeguard on one, the administrator confirms it with the passkey [for this one act](accounts.md#step-up-once-more-for-what-matters).
Everything else is saved at once. Taking away is never slowed down.

Later (cut D) idp describes itself with a manifest, too, and "Bob gives roles in Field Notes" becomes a grant like any other, with the rule of Kubernetes: nobody gives what they do not
hold.

### One account, one source of rights

A program that had roles of its own has a setting with three values:

| | Who decides | For |
|---|---|---|
| `own` | the program's own roles | as today, and always without idp |
| `compare` | the program's own roles; the log says where idp would answer differently | a week before the change |
| `idp` | idp, for accounts connected with it. Others keep the program's roles | afterwards |

Never both at once for the same account: nobody could say any more why somebody may do something. The page at idp shows which value a program runs with. `create-admin` stays the emergency
door of each program.

**The reverse proxy stays outside**, here edgegate, the author's. Whoever controls idp must not control what rolls out and reaches everything else, so it takes no roles from idp.

## The pages

All of it under *Administration*, from the parts that exist (`Section`, `Row`, `Person`, `Tile`, `Choose`, the map), so all four looks wear it without knowing about
it. One entry in the navigation came with cut B: *Rules*. The sketches show content and order, not the look, and are from before building: [some things](#built-differently)
are different now. KataLab in them is the author's learning platform.

**Two principles from the [studies](permissions-research.md#what-people-get-wrong):** show what *results* and not only what was set; and always say what a change does, for people are
just as sure of themselves when they are wrong.

### Overview: the map learns roles

A stop today says "may use it". For a program with a manifest it says as what:

```text
                 Field Notes    KataLab     Gitea
  Everybody      ──●──────────────────────────●──
                  Reader                    may use it
  Family  4      ──●──────────────●
                  Editor        Learner
  Single people  ──●
                  Admin 1
```

Pressing an empty place asks "Let *Family* into *KataLab* as [Learner ▾]?" with the effect below it. Giving a role lets in: nobody has to do two things, as with authentik. *Worth a look* gets
new lines: "Field Notes asks for more", "Bob's role ends in 3 days", "an own role that nobody has".

### Program: *Roles*

```text
  Field Notes                                     Rights from: idp · arrived 4.119, just now

  WHO                                                                [ Give a role ]
  Family (4)         Editor                     whole program            by Ada, 12 Nov
  Bob                Administrator              until 30 June   "moves the archive"
  Everybody          Reader                     with the program

  WHAT THE ROLES CONTAIN                 Reader   Editor   Administrator   Night shift (own)
  read     Read pages                      ●        ●           ●               ●
  read     Export everything  ⟲                                 ●
  change   Write pages                              ●           ●
  manage   Manage people      ☺                                 ●
                                                                    [ New role of your own ]
  ⟲ asks again who it is    ☺ people only, no keys

  WAITING   Version 13 gives more: Family (4) could *Delete notebooks*.    [ Look at it ]
```

An own role is made from chosen actions, never by "all". When the program later brings actions, the row says "3 actions came since".

### Give a role

One page, not a wizard. The effect at the bottom changes with every choice.

```text
  Give a role in Field Notes

  Who      [ Bob                    ▾]   person or group
  Role     (•) Editor         writes pages
           ( ) Administrator  also manages people, exports everything
  Until    [ no end ▾]        no end · a day · a week · a date
  Why      [                        ]   shown here and in the log

  WHAT CHANGES
  + Bob can now: Write pages
    Bob could already: Read pages   (Reader, as everybody)
    Bob is let into Field Notes, which was not so before.

                                                       [ Give ]   touch needed: no
```

If nothing changes, it says so and by what: "Bob can do this already, as a member of Family." For a group each member who gains is named, ten at most, then a number.

### Person: *What they may do*

```text
  Bob
  Field Notes   Administrator   given to Bob, until 30 June "moves the archive"
                Editor          through Family
                Reader          as everybody
                Not from outside: Manage people          rule "Managing from home"
  KataLab       Learner         through Family
```

The result first, then where it comes from, so that "take it away" can say honestly: "Bob keeps *Editor*, through Family." The page of a group says the same the other way round: what
membership gives, in every program.

### Rules

```text
  Rules                                                                   [ New rule ]
  Managing from home     Nobody manages anything in any program,
                         unless from Home or with a passkey.
                         Holds in 3 of 3 programs   · concerns 2 people today
  Networks               Home  192.168.0.0/16 …
```

The form is the sentence itself with four choices in it. Below it stands the effect: "Ada and Bob can manage only from Home from now on. **You are not at Home now**: from here you could not
manage Field Notes any more." A rule that would shut out the last person who manages a program can be saved, but only after saying so; idp itself is not under these rules before cut D.

### Why not?

```text
  Why can  [ Bob ▾]  not  [ Manage people ▾]  in  [ Field Notes ▾]  ?
  From     [ somewhere outside ▾]    signed in  [ with a password ▾]

  ✓  Field Notes heard from idp 4 s ago
  ✓  Bob may use Field Notes                              through Family
  ✓  A role contains it: Administrator                    given to Bob, until 30 June
  ✗  Rule "Managing from home"
       ✗ from Home        ✗ with a passkey
  →  No. It would work from home, or signed in with a passkey.
```

If no role is there, it names what comes closest: which roles contain the action, who has them, and whether Bob had one until lately. The entry is linked from the person, the program and the
log.

### A program asks for more

```text
  Field Notes, version 12 → 13
  WHO GETS MORE
  Family (4)          can  Delete notebooks                 role Editor
  WHAT GETS WEAKER    nothing
  ALSO NEW            Archive a page (change), in no role
  RETIRED             Print a page
                                           [ Accept ]   [ Not now ]   touch needed: no
```

*Not now* keeps version 12 and the entry on the first page. The program runs on; the new actions are refused there.

### Built differently

What came out otherwise than planned, or was still open. First the roles:

| | Now | Why |
|---|---|---|
| What the roles contain | the roles as buttons, below them the actions of the one chosen, by level | a table of roles and actions does not fit on a phone, and eight roles do not fit anywhere |
| Give a role | the map leads there too: a free place knows who, and where | one page with the effect instead of a second, small one without |
| Group | a page of its own: what it gives, who is in it | US2.2 had no place |
| "Can do this for longer" | lines of their own when only the end of a right moves | "can now" and "can do this anyway" stood there at once, both true and together nonsense |
| First manifest | waits if somebody who may use the program gains by it, for `everyone` roles count at once | it is not the empty case it seemed to be |
| Clocks | a sign-in may lie up to 60 s in the future | the clocks of two machines never agree to the second |
| Several needs | the strongest is named: passkey before second factor before signing in again | whoever satisfies it satisfies the others |
| Wrong question | "mistake" comes before "not let in" | a mistake of the program must show in its log, whoever happens to ask |
| `epoch` | the time at which the installation or the restore began, in seconds | it goes up by itself, and nobody has to keep it anywhere |

Then the rules:

| | Now | Why |
|---|---|---|
| "Who gains by this?" | compared over all cases: every place that a network makes different, each way of signing in, lately or not, in person and by a key | one comparison "from here, now" would miss that a rule got weaker for somebody who is elsewhere |
| "Can do this in more cases", "in fewer cases" | lines of their own beside "can now" and "can no longer" | a rule seldom takes a right away, it narrows it |
| More cases for what manages | needs the touch, like a new right | taking away a fence is giving |
| "From where you are now" | a part of its own below the effect, for whoever makes the change | it is about this moment and one person, not about rights |
| Removed rules and networks | are gone; the log keeps what they said | unlike a grant, nobody asks "which rule was there until last week?". When several instances come, they need a trace ([below](#what-the-two-ideas-need-from-it)) |
| Network in a rule | cannot be removed | the rule would become stricter or looser without anybody having said so |
| Where addresses come from | the kit notices that a program passes them and tells idp; no setting | a setting would be a second place to say the same, and to forget it |
| Rules when a program compares only | shown as not holding there | its own roles still decide |
| `proof` in a manifest | the page of roles marks such actions; a version that drops it waits for a yes | it is a safeguard like `person_only` |

## Tried on paper

Manifests were written for three programs of the author, from one with two roles to one with 21 permissions. All three hold to the schema, and the largest gives its roles exactly the permissions that its code gives them (compared by a script).
The evaluation was tried with a throwaway prototype of 50 lines and
[35 questions](../specs/004-permissions/contracts/cases.json). One of them found a hole in the design: a key could satisfy "signed in lately" with the sign-in of its owner. Now a key never proves anything.

| Seen | Taught |
|---|---|
| "Manage people" also lets one see what everybody has made | that is two things, so two actions. So are "write posts" and "edit the posts of others" |
| *May control printers* follows from no role, not even administrator | roles must be able to stand alone |
| A page that controls a machine stays open for hours | it wants a no within ten seconds: 2 s is enough |
| "Only one's own posts" | stays in the program |
| A program asks by action already, and its rights come from one function | small work: the source changes, not the places that ask. It can write its manifest itself, from the list in its contract |
| A program asks for a flag or a role, in a hundred places | large work, and the manifest is the small part of it |
| Rights hang on organisations, which are the program's own data; idp knows none of their names | giving must **begin in the program** |

From the last row follows how cut C works: idp does not list things it does not know. The program shows "give somebody rights on this", which opens idp's form with
kind, id and title of the thing. idp keeps the title only to show it.

Not suitable: a program in which everything is ownership and one flag makes the administrator; and the reverse proxy ([above](#one-account-one-source-of-rights)).

## In which order

| Cut | Contains | Needs | Worth it because |
|---|---|---|---|
| **A Roles** | manifest, grants for whole programs, own roles, bundle, kit, *Roles*, *Give a role*, *Why not?*, weighing, `compare` | 009 | rights of all connected programs in one place, with an end and a reason, and an answer to "why not?" |
| **B Rules** | rules, networks, `proof` and going back to idp for it | A | one sentence protects every program, also the next one |
| **C Things** | grants on one thing, begun in the program | A, and a program that needs it | somebody looks after one organisation, or one printer |
| **D idp itself** | idp's own manifest, handing on administration | A | "Bob looks after KataLab and nothing else" |

**A before 002: yes.** Neither needs the other: the bundle is fetched, not announced. What A does not have without 002 is the end of a *session*: somebody who was
suspended is still signed in at the program, but may not do anything there.

**What it costs.** The [plan](../specs/004-permissions/plan.md) counts the parts. A is about as much as [009](../specs/009-sign-up-and-kit/spec.md), which was planned and built in one day: one module in the core, one migration with
four tables, two endpoints, nine calls, four pages, the evaluator in two languages. After that each program costs its own work, little or much ([above](#tried-on-paper)). And a week of `compare`, which is
only waiting. B is about half of A.

**The first program** is one that asks by action already. One with a single flag would show nothing about the model.

### Later, not planned

Rights that were not used for 90 days, and refusals, both reported by the kit; a rule that only watches; asking for a right by a button; an assertion kept as a test ("Bob must never
manage Field Notes"); roles as a claim for finished software; the evaluator in TypeScript.

## What the two ideas need from it

Not planned here, only kept possible. Both were built later: [pairing](pairing.md), [instances](instances.md).

**Pairing** ("a USB port for services"):

- The manifest says everything about itself, and who sends it is told by the key. So a tool can bring it with its first knock.
- Approving a tool *is* accepting its first manifest and choosing who gets which role, on one page.
- A tool that is connected opens nothing: without a grant nobody is let in.

**Several instances:**

- Grants and rules are rows of their own with an id, not one big document, so two changes at two places seldom meet.
- What was taken away leaves a trace, so that a late copy does not bring it back.
- If two changes do meet: **the narrower one wins**, never the later one. For rights, "the later time wins" would mean that a cut-off instance can give back what was taken.
- The bundle is computed from the state, so each instance can make it. Then `epoch` and version need an order that holds for all of them, and the bundle a signature. Both are open.

## Decisions that are Jean's

All five decided on 2026-12-25, as recommended.

| # | Question | Decision | Hard to change later? |
|---|---|---|---|
| P1 | Own closed form instead of Cedar? It changed the wording of principles II, III and VII ([text](../specs/004-permissions/plan.md#complexity-tracking)) | **yes.** Cedar checks our answers in the tests only. Its Go and Rust versions [answer differently](permissions-research.md#cedar-weighed-again) today, in the first rule we would write | no: grants and rules are our own rows, and the translation to Cedar exists in the tests |
| P2 | Roles before 002, on their own? | **yes** | no |
| P3 | One program after the other, each with a week of `compare`? | **yes** | no |
| P4 | Rules (cut B) directly afterwards, the first one "nobody manages anything, unless from home or with a passkey"? | **yes.** It is the smallest step that protects everything at once | no |
| P5 | Grants on single things (cut C) now or when a program needs them? | **wait.** In nine programs that were looked at, no right is bound to one thing, except by ownership or membership | no, the format has room for it |

Taken with them: `manage` as one of three levels that every action must have (**this one is hard to change later**, it stands in every manifest); the reverse proxy stays outside; more right to manage always needs a
touch.
