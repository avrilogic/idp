# Permissions: what others do, and what goes wrong there

Research for [permissions](permissions.md) and [004](../specs/004-permissions/spec.md), made on 2026-12-25 because Jean, the author, wants a rights system
that carries many applications, with AWS as the model and without its known problems.

How to read it: every claim has its source. A date in brackets is the date of the page; without one, the page has none and was read on
2026-12-25. ✓ means that the wording or number was looked up in the source a second time, or tried out here. What could not be checked is
listed [at the end](#not-verified).

## What it changed

| Before | Now | Because |
|---|---|---|
| Cedar evaluates, in idp and in each service | a small evaluator of our own for a closed list of conditions; Cedar only checks it in the tests | the Go and Rust versions of Cedar differ in exactly the policy we would write first ([tried](#cedar-weighed-again)); the questions that matter here ("who gains?", "who may?", "which ones?") are easy in a closed form and hard in a language |
| Waits for phase 002 | can come before it | a list of rights is a state, not an event: asking "do you have something newer than version 118?" needs no event stream |
| Policies allow and deny | roles allow, rules only take away | people get allow against deny wrong ([numbers](#what-people-get-wrong)) |
| `sensitive`, `second_factor`, `administrative` as separate marks | one required `level` for each action: read, change, manage | it lets one rule speak about **all** programs. AWS marks its actions like this, but a policy cannot use the marks |
| A role on one course as the main example | whole program first; single things when a service needs it | [in nine services](#what-our-services-need) no right is bound to one thing, except by ownership or membership |
| Nothing said about groups | whoever joins a group gets its rights, so joining is weighed like giving | the ways around "give a right" are the classic hole of AWS ([escalation](#where-aws-hurts-and-our-answer)) |

What held: decisions in the service from a copy, manifests without wildcards, a wider manifest waits for a person, "an error is a no", the
statements stored in a form of our own.

## What our services need

Nine programs of the author were read on 2026-12-25: from one with a single flag for the administrator to one with two dozen permissions and roles of its own. What follows:

1. **Roles for a whole program cover nearly everything.** What is bound to one thing is ownership ("my designs") or membership, which are product
   data and stay in the service.
2. Some ask by the name of the action already. There the source of the rights changes, not the code that asks. Others ask for a flag or a role, in a hundred
   places: there most of the work lies in the program.
3. Where there are keys, one rule holds everywhere: a key can do at most what its owner can. And an agent is never an administrator.
4. Some need the opposite question: *who may do this?*, to send them a mail.
5. A page that controls a machine and stays open needs the withdrawal within ten seconds.
6. Hardly any program listens when its provider ends a session (back-channel logout). So a role that is only handed over at sign-in cannot
   be taken back.
7. **Who controls idp must not control the reverse proxy** and whatever rolls out programs. It takes no roles from here.

### What goes wrong in small policy engines

Not only the large ones have traps. What can happen to a program that builds its own, and what it teaches:

| Trap | Lesson |
|---|---|
| no policy means "everything allowed", so that old users go on working | nothing said is a no, also for a missing or damaged record |
| a role that does not exist is passed over, a deny role as well | what cannot be read never widens |
| a deny is missed when the request names the thing by id and not by name | one name for a thing, and it is an id |
| a new call falls under `host.*` the day it is written | no patterns in what allows |
| the form takes any text; typos are saved | choose from a list, never type |
| no way to ask "why not?", nothing to preview | both from the first day |
| a role's signature covers no version, so an old one can come back | versions that only go up |

## How AWS decides

```mermaid
flowchart LR
    D{a deny<br/>anywhere?} -- yes --> NO[denied]
    D -- no --> G{do the fences allow it?<br/>RCP, SCP, boundary,<br/>session policy}
    G -- no --> NO
    G -- yes --> A{does an allow name it?<br/>identity or resource policy}
    A -- no --> NO
    A -- yes --> Y[allowed]
```

Seven kinds of policies take part. Two of them add up (what hangs on the person and what hangs on the thing), the others only narrow; a deny in any of
them wins; nothing said is a no ([evaluation logic](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_evaluation-logic.html), 2025-01-30). There are exceptions
that hang on *who* is named: a policy on a thing that names a session goes past two of the fences, one that names the role does not
([order](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_evaluation-logic_policy-eval-denyallow.html)). Between two accounts both sides must allow.

| AWS | Here |
|---|---|
| service, action, resource | program, action, thing |
| managed policy, permission set | role (from the program's manifest, or one's own) |
| attaching it to a user or group | giving a role |
| resource policy | none: there is one place to look |
| SCP, RCP, permission boundary | rule for all programs |
| condition | "unless" of a rule, from a closed list |
| session policy | the limit of a key |
| `sts:AssumeRole`, `iam:PassRole` | none; machines and agents come in [006](../specs/006-machines-and-agents/spec.md) |

**Worth taking:** nothing said is a no, a deny wins, the order never matters, a fence above everything that nobody below can lift. **Not taken:** seven
kinds of policies, resource policies, patterns, a language in JSON.

## Where AWS hurts, and our answer

| # | Problem | Evidence | Here | |
|---|---|---|---|---|
| 1 | **Rights are far too wide**, and nobody notices | 12.2 % of the roles for other companies are dangerously wide ✓ ([Datadog](https://www.datadoghq.com/state-of-cloud-security-2025/), 2025-10); 99 % of 680,000 identities had rights unused for 60 days ([Unit 42](https://unit42.paloaltonetworks.com/iam-cloud-threat-research), 2022-04) | no patterns in roles; the page for giving a role shows what is in it; gifts can end by themselves and carry a reason | **partly**: "not used for 90 days" needs numbers from the services, that is *later* |
| 2 | **"Access denied" without a reason** | since 2026 the message can name the policy, but if several kinds deny, it names only one ✓ ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/troubleshoot_access-denied.html)); a page that explains a refusal by its number came in 2026-11 and covers some calls ✓ ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/troubleshoot_access-denied-authorization-id.html)) | every answer carries its reason from the first day; the person reads what is missing and who can help, the administrator all of it | solved |
| 3 | **Size limits** push people to patterns | 6,144 characters for a policy, 10,240 in a role ✓ ([quotas](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_iam-quotas.html)); AWS's own advice when it is full: use wildcards ([re:Post](https://repost.aws/knowledge-center/iam-increase-policy-size)) | roles are rows in a table. Limits exist against misuse (300 actions, 50 roles a program), far above the largest we have (24) | solved at our size |
| 4 | **Changes take effect late**, and nobody says how late | AWS names no number ✓ ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/troubleshoot.html#troubleshoot_general_eventual-consistency)). Measured: 289 s in the middle on open connections, about 600 s on new ones ✓ ([410 tries](https://hackernoon.com/i-revoked-aws-credentials-410-times-heres-what-i-found), 2026-12-04, one author). A deleted key could still make a new one for 4 s ✓ ([OFFENSAI](https://www.offensai.com/blog/aws-iam-eventual-consistency-persistence), 2025-12-07). Google: typically 2 minutes, groups up to hours ✓ ([docs](https://docs.cloud.google.com/iam/docs/access-change-propagation)) | about 2 s when connected; the page shows for each program whether the change has arrived; when idp is away, 24 h, and 15 min for managing | solved, with a limit that is written down |
| 5 | **Confused deputy**: a service does for one what only another may | stolen keys of one vendor opened its customers' accounts for 12 days, with every "external id" correct ([Wiz](https://www.wiz.io/blog/qubole-cross-account-access-abused-in-the-wild), 2026-11-09) | a program is known by its key and hears only of its own people; no program acts for a person at another one | **open** for programs that call each other: [006](../specs/006-machines-and-agents/spec.md) |
| 6 | **Rights that lead to more rights** (`PassRole` and the like) | 65 known ways, 42 % of them not found by the tools tested ✓ ([pathfinding.cloud](https://securitylabs.datadoghq.com/articles/introducing-pathfinding.cloud/), 2025-12-17); 93 by now (counted on its list) | few ways exist, and one function guards all of them: it compares who may do what before and after, whatever was pressed. More right to manage needs a touch of the passkey. Programs hand out nothing | solved for what is built; delegating ("Bob gives roles in KataLab") comes later, with the rule of Kubernetes ✓: nobody gives what they do not hold ([docs](https://kubernetes.io/docs/reference/access-authn-authz/rbac/#privilege-escalation-prevention-and-bootstrapping)) |
| 7 | **More and more roles** | 78 % of companies have a role unused for 90 days ([Orca](https://orca.security/resources/blog/identity-hygiene-inactive-identities-orca/), 2025-07) | roles come with the program and are few; the *group* joins roles of several programs, so no role for that is needed | partly: own roles can pile up. The page shows who has one, and offers to remove those nobody has |
| 8 | **Hard to test** | the simulator leaves out a whole kind of policy, and can differ from the real answer ✓ ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/access_policies_testing-policies.html)) | "Why not?" runs the same code as the services. What changes is computed for every person and action, no sample | solved, because the conditions are few |
| 9 | **New actions fall under old patterns** | 24,066 actions in 477 services (counted from [AWS's list](https://docs.aws.amazon.com/service-authorization/latest/reference/service-reference.html)); updates of AWS's policies reach everybody at once ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/access_policies_managed-vs-inline.html)). In 2021 one of them held the right to read all storage for some hours by mistake ✓ ([bulletin](https://aws.amazon.com/security/security-bulletins/AWS-2021-007)). Kubernetes warns of the same ✓ | **a role names its actions; only a rule may describe them.** A new action is in no role, and under every rule that fits. A program that wants to give more waits for a yes | solved |
| 10 | **A missing value can allow** | a condition on a key that is not there is true when it is negated ✓ ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_elements_condition_operators.html)); `ForAllValues` is true for nothing at all ✓ ([docs](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_condition-single-vs-multi-valued-context-keys.html)) | conditions are only ever said positively ("from home"). Unknown is "not from home", so the rule applies | solved |
| 11 | **Rights by labels** (ABAC): who may change the label changes the right | AWS shows a long policy only to protect labels ([blog](https://aws.amazon.com/blogs/security/securing-resource-tags-used-for-authorization-using-service-control-policy-in-aws-organizations), 2020, changed 2026-09); 131 of 419 services cannot do it (counted) | no labels. Groups are the only label, and changing them is weighed like giving a right (6) | solved by leaving it out |
| 12 | **Names that match nothing** | of 19,685 calls 407 have no action of the same name (counted) | the program names its actions in its own words, with a title; a test in the service compares list and code | solved where the test is |
| 13 | Several kinds of policies, and exceptions by *who* is named | above | two kinds, no exception | solved |

One more thing AWS has and does not use: it marks each action as reading, writing or managing rights ✓ (`IsWrite`, `IsPermissionManagement`,
[service reference](https://docs.aws.amazon.com/service-authorization/latest/reference/service-reference.html)), shows it in summaries, but has no policy element for it. "Outside the LAN nobody
manages anything" has to be written there with thousands of names. With the mark in our manifest it is one sentence.

## Others

| System | Good idea, taken | Does not fit, or goes wrong |
|---|---|---|
| **Google Zanzibar** ([paper](https://www.usenix.org/conference/atc19/presentation/pang), 2019), OpenFGA, SpiceDB | a decision must be at least as new as the thing it protects: our `(epoch, version)` is the small form of its *zookie* | a server to ask, and every service has to write its relations there as well as in its database ([dual writes](https://authzed.com/blog/the-dual-write-problem), 2025-01). For sharing among millions |
| **Google Cloud IAM** | *Troubleshooter*: each rule with "fits" or "fits not", and "unknown" as an answer of its own ([docs](https://docs.cloud.google.com/policy-intelligence/docs/troubleshoot-access)); its own roles are kept up, copies are not ([docs](https://docs.cloud.google.com/iam/docs/roles-overview)) | the simulator replays 90 days of logs because it cannot compute all cases; we can |
| **Azure RBAC** | rights are inherited downwards from where they were given; time-limited roles | `NotActions` looks like a deny and is none ✓ ([docs](https://learn.microsoft.com/en-us/azure/role-based-access-control/role-definitions)): another role gives it back |
| **Kubernetes RBAC** | only adds, nobody gives what they do not hold | no way to say "not from outside" |
| **Cerbos** 0.58, **Casbin** 3 | a table of cases beside each policy | a server beside each service; or a meaning that depends on a file in each project |
| **OPA** 1.23 | bundles with a version, kept for restarts, fetched when changed ([docs](https://www.openpolicyagent.org/docs/management-bundles)); a log of decisions with number and version | a language for much more than this |
| **Oso** | | its library is archived since 2026-10-22 ✓ ([repo](https://github.com/osohq/oso)); what remains is a cloud service |
| **AuthZEN** Authorization API 1.0, final since 2026-01 ✓ ([announcement](https://openid.net/authorization-api-1-0-final-specification-approved/)) | the form of the question: subject, action, resource, context. Our `check` has the same four, so a door for strangers can be added | asks over the network each time |
| **Keycloak** 26.8 | a page that evaluates a case | its authorization service decides on the server; two permissions could deny each other depending on the order ✓ ([bug](https://github.com/keycloak/keycloak/issues/56110), 2026-12-11) |
| **ZITADEL** 4 | roles belong to a project (a program) | roles for a whole program only |
| **authentik** 2026 | roles of a program ("entitlements"); trying a policy without effect | the same people have to be entered twice, for the role and for getting in ✓ ([open](https://github.com/goauthentik/authentik/issues/13262) since 2025-02). Here giving a role lets in |

None of the self-hosted ones lets a program announce its rights by itself, keeps up with its versions and says who gains by a new one. That part is ours.

### Announcing rights, and new versions

| Who | How | Taken |
|---|---|---|
| **GitHub Apps** | more rights wait for each owner's yes, the app runs on with the old ones; fewer count at once ✓ ([docs](https://docs.github.com/en/apps/maintaining-github-apps/modifying-a-github-app-registration)) | exactly this |
| Chrome extensions | an update that wants more is switched off until accepted ([docs](https://developer.chrome.com/docs/extensions/develop/concepts/permission-warnings)) | no: a deployment would stop the program |
| Android | permissions were put into groups in 2014, and updates gained quietly within a group ([report](https://thehackernews.com/2014/06/google-play-store-update-allows-apps-to.html)); still seen in 17 % of 2.24 million apps ([study](https://arxiv.org/abs/2605.27667), 2026-05) | the comparison is made for each action, never for a group or a role |
| Microsoft Entra | roles have a fixed id; they are switched off before they are deleted. But a role that is off **goes on being handed out** ✓ ([docs](https://learn.microsoft.com/en-us/entra/identity-platform/howto-add-app-roles-in-apps), 2026-12-05) | names never change their meaning; "retired" is defined: it is asked for by nobody, given by nobody, and waits for a rollback |
| Google Cloud | its own roles grow with its services, copies by customers do not | one's own roles say how many actions came since |

### What people get wrong

This is about the pages. The studies are old but careful, and nothing newer contradicts them.

| Finding | Source | Follows |
|---|---|---|
| Showing the rights that **result**, beside those that were set, raised success in one task from 25 % to 100 % ✓ | Maxion and Reeder, 24 people, in [Reeder's thesis](https://www.csd.cmu.edu/sites/default/files/phd-thesis/CMU-CS-08-143.pdf), 2008 | every page for giving shows the result before saving |
| People were just as sure of themselves when they were wrong | the same | do not wait for doubt: say what changes, always |
| A grid that shows results: 83.6 % right against 56.5 % with Windows' lists ✓ | the same, 36 people | the map of [011](../specs/011-administration/spec.md) is such a grid; it gets the roles |
| "Deny wins" is **hard**: 53.2 % right, against 76.4 % when the narrower rule wins ✓ | the same, chapter 7; [CHI 2011](https://scholars.duke.edu/publication/1494040) | no deny among the roles at all. A deny exists only as a rule, on a page of its own, as a sentence. It wins there because everything else is unsafe when something fails |
| Nobody likes exceptions; four of the thirteen who were asked forbid them ✓ | [CHI 2009](https://reitermk.github.io/papers/2009/CHI.pdf) | an exception ends by itself: gifts with a date and a reason |

**Rights in the sign-in token?** Only as an extra for finished software. They grow (Entra leaves groups out above 200, [docs](https://learn.microsoft.com/en-us/security/zero-trust/develop/configure-tokens-group-claims-app-roles)), and they
are as old as the sign-in: with us up to 30 days.

## Cedar, weighed again

Versions on 2026-12-25: `cedar-policy` 4.16.0 (2026-12-16 ✓), `cedar-go` 1.9.5, `@cedar-policy/cedar-wasm` 4.16.0 for TypeScript, 13.5 MB unpacked ✓.

**What speaks for it.** Clear meaning, proven in a model; a checker for policies; official libraries for our three languages; since 2025-10 with the CNCF.
Conditions with *and*, *or*, *like*, ready on the day somebody needs them.

**What we found when we looked closer:**

1. **A policy that fails is skipped.** Cedar does so on purpose: one bad policy should not close an application ✓ ([reason](https://docs.cedarpolicy.com/auth/authorization.html)). For a deny
   that means "allowed". The old design had an answer (any error is a no).
2. **The two libraries differ, today.** Tried here with `cedar-go` 1.9.5 and with 4.16.0 in Rust (as `cedar-wasm`): *forbid unless from 192.168.0.0/16 or 10.0.0.0/8*, asked from outside ✓:

   | Written as | Rust says | Go says |
   |---|---|---|
   | `context.ip.isInRange(ip("192.168.0.0/16"))` | denied, right | denied, right |
   | `context.ip.isInRange(ip("192.168.0.0/16"), ip("10.0.0.0/8"))` | denied, right | **allowed**, with an error beside it: "takes 2 parameter(s), but 3 provided" |
   | the first one, and the program sent no address | **allowed**, with an error beside it | **allowed**, with an error beside it |

   The second form is new in the Rust library with 4.15 ([changelog](https://github.com/cedar-policy/cedar/blob/main/cedar-policy/CHANGELOG.md)). So idp, in Rust, would have checked and accepted a rule that a service in Go cannot
   read. It can be written around, but the promise "both libraries, tested against each other" does not free us from testing them ourselves.
3. **It moves.** Eight security notices since June 2026 ✓ ([Rust](https://github.com/cedar-policy/cedar/security/advisories), [Go](https://github.com/cedar-policy/cedar-go/security/advisories)), one of them the case from point 1 again: a value in the data
   makes a deny fail, the answer is "allow". A new version about every month ✓. For Rust it brings about 160 packages, while idp's core has four.
4. **It answers one question of five.** "May she?" comes with the names of the policies. "Which ones may she?" is experimental and only in Rust. "Who gains by this change?" needs a separate solver and
   answers with an invented example, not with Bob. "Who may do this?" and "what is missing?" are ours to write either way.

**A closed form instead.** A role that names actions, a person or group, one thing or all, an end; and rules with a fixed list of conditions. There is
nothing to parse, and because everything is finite, every question is answered by trying all cases: ten people, ten programs and thirty actions are 3,000.

| | Own closed form | Cedar | OPA | OpenFGA, SpiceDB | Cerbos | Casbin |
|---|---|---|---|---|---|---|
| decides in the service, also without idp | yes | yes | yes | no | program beside it | yes |
| Go, Rust, TypeScript | about 150 lines each, one set of cases | yes, yes, 4.4 MB | yes, by others, yes | clients | clients | yes, not alike |
| an error is a no | by construction | our code around it | we write it | | not across roles | depends on a file |
| "who gains", "who may", "which ones" | exact, by counting | no, or experimental | no | the last two | the last | no |
| conditions beyond the list | **no** | yes | yes | few | yes | some |
| foreign code to keep up to date | none | much | much | a server | a server | some |

**Recommended: the closed form**, with Cedar as a second opinion in the kit's tests: the shared cases and some thousand random ones are translated to Cedar, and both must
say the same. That keeps its proof as a yardstick without shipping it.

**The risk is known:** a list of conditions grows into a language. So the line is drawn now: at the first condition that needs *and* inside *or*, or a
comparison between two values of a request, the form is not extended; Cedar takes over. The statements are stored as our own rows and translated in the tests already, so the way there stays
short. The first review of this design had advised "roles only, Cedar later" ([review](review.md#not-taken-over)); it was right.

This touches principle VII of the constitution, which wants policy evaluation from a maintained library. The reason behind it, no
home-made cryptography and no home-made language, is respected; the wording is not. So it was [Jean's decision](permissions.md#decisions-that-are-jeans): yes, on 2026-12-25.

## Not verified

- That a new action falls under an old AWS pattern is nowhere said in one sentence by AWS; it follows from how patterns work.
- The numbers of Unit 42, Orca and Re:Post, and of Microsoft (2 % of granted rights are used, 2024; the page refuses automatic reading and is therefore not in the table), come from the vendors
  themselves. They sell tools against it.
- The delays measured by the 410 tries are the work of one author.
- "Counted" numbers about AWS were counted by a script of ours from AWS's published list, once.
- No study of recent years was found that watches administrators with today's tools.
- Speed of the evaluators was not measured. With the sizes here it does not decide anything.
