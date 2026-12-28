# Plan: Machines and agents

**Spec**: [spec.md](spec.md) · **Design**: [accounts](../../docu/accounts.md#machines-and-agents) · **On the wire**: [contracts/http.md](contracts/http.md) · 2026-12-26

## What is built where

| Repository | What |
|---|---|
| idp | a module `agent`: keys, connections of agents over OAuth, wishes of agents; pages for them; AuthZEN |
| idp-kit, Go and Rust | the guard knows keys from the bundle; what a program with MCP has to say about itself; who did it, for the log |
| starter-template | an API that takes a key in place of a session |

## Decisions

| | Decided | Why |
|---|---|---|
| M1 | **A key is the service account.** One thing with a name, an owner, a kind (*agent* or *script*), limits, an end, and a secret that can be made anew. No second level of accounts with keys below them | "Jean (agent: claude)" needs one name. Rights are the owner's in any case (FR-502), so an account of its own would have nothing of its own. Supplement of 2026-12-28 ([S1](../016-service-identity/spec.md#decisions-that-are-jeans)): this holds for whatever works in place of a person. A program that works for itself is no key and gets roles of its own |
| M2 | **A connection over OAuth is the same thing** with a secret that changes by itself. In the lists, the bundle, the log and when it ends nothing tells them apart | One way to check, one to end |
| M3 | **Keys travel in the bundle of rights**, as hashes, format 2. No list of its own, no introspection, no signed access tokens | The bundle arrives within two seconds, is kept on disk, says how fresh it is and stops counting when it is too old. Whoever is suspended is not in it, so their keys end with them |
| M4 | So a key works at **programs whose kit reads format 2**, thus with a manifest. Others are not offered | Without a manifest idp could not say what *read only* is |
| M5 | A limit per program: *read*, *change* (which includes reading) or chosen actions. Resolved into names of actions when the bundle is made. Never what manages, unless chosen by name; never `person_only` | An action that a new version brings is covered by *read* without asking again, and what manages is never a surprise |
| M6 | OAuth for agents has **an issuer of its own**, `<issuer>/agents`, with its own metadata, authorize and token addresses | Nothing that belongs to signing in (`provider`) learns of a second kind of client, and no token of one side is ever looked at by the other |
| M7 | Clients of agents are known by their **metadata document** (their `client_id` is its address), not by registration | The standard of 2026-07-28 keeps RFC 7591 for old clients only. No open door that writes rows. idp fetches the document only after somebody has signed in, from public addresses only, without following redirects, 5 kB and 5 s at most (T48) |
| M8 | A key ends on the day it is given, 90 days to begin with. It may have no end, since 2026-12-28 also for an agent. A connection: at most a year | FR-501. Keys that ran out in silence would stop several programs at once. Whether it is an agent the owner says; what comes over OAuth always is one, and is connected again with a click |
| M9 | Making a key, widening it and connecting an agent need a **sign-in of the last 15 minutes** with the strongest factor, and a mail goes out, as for a new passkey | T32. The gate exists (`Unproven`) |
| M10 | An agent that lacks something **asks with its own key**; its owner sees the wish and widens the key, or sees which role it takes and whom to ask | Story 4. A wish changes nothing by itself |

### While building

| | Decided | Why |
|---|---|---|
| M11 | **A new password by recovery, or an administrator who sets an account back, deletes all keys.** An ordinary change of the password does not. Suspended: they rest | a hole in the plan: a thief could have left a key behind (T58). An own change is made by somebody who is signed in and sees the list |
| M12 | A limit is a level **and** chosen actions beside it, not one or the other | a wish that is granted adds one action; without this, *look* would have to become a list and lose what a new version brings |
| M13 | A connection is for **exactly one program**, for good: neither its owner nor a wish can give it another | `resource` names one, and what one program sees is then worth nothing at another (T59) |
| M14 | An old refresh token still counts for **30 seconds** after its use. Later, or a code used twice: the connection ends and its owner gets a mail. The same if two that were given for one token are both used | the answer can be lost on the way, and then an honest app would be thrown out; that would teach people to say yes without reading. But whoever steals a token in those 30 seconds would have a second chain that nobody finds |
| M15 | What only wants a **proof** (`proof` in the manifest) is not offered for keys, like `person_only` | a key cannot show that somebody has just signed in, so it would be a no in any case |
| M16 | Whoever asks is asked to sign in **before** idp reads the document of the app or writes anything down | strangers cannot make idp call addresses (T48) |
| M17 | Keys do **not count the state of rights up**; the version of the bundle does. One version for both formats | else a key made by Bob would refuse the change of rights that Ada is weighing at this moment. The trap that comes with it stands in the [contract](contracts/http.md#what-the-kit-does) |
| M18 | No to a wish counts for 30 days; one mail until somebody has looked; 20 wait at most, 30 calls an hour; the reason stands on the page only | an agent must not tire its owner out, and its words do not belong into a mail that comes from idp |
| M19 | No registration for apps without a metadata document, no own schemes, no answers to pages of other sites | none is needed by an app that follows the standard of 2026-07-28; a key by hand does it for the others |
| M20 | Access tokens that follow one another **do not ring the bell** | each would make every program of the tenant ask again, every hour for each connection. The kit asks by itself when it sees one that it does not know |
| M21 | When a manifest gives an action another name, **limits take the new name** in the same transaction; in the bundle the old one stands beside it as long as it still works | else a key loses an action by an update of the program. Own roles keep both names; a limit does not, so that what its owner takes away later does not come back by the next manifest |
| M22 | The page and its title name an app **by its host**; what it calls itself stands in a line of its own, without quotation marks of ours and without characters that turn text round | a name can say anything, also "from claude.ai" (T56) |

## Tables (`0021_agents.sql`)

| Table | |
|---|---|
| `agents` | keys and connections: id, version, owner, name, kind, `client` (address of the metadata document, for connections), created, ends, hash of the secret and of the one before, how often it asked for more in this hour |
| `agent_limits` | per program: level, chosen actions, last used |
| `agent_requests` | an authorization under way: client, redirect, PKCE, state, resource, scope; bound to the browser; 15 minutes; how often its document was fetched |
| `agent_codes` | hash, agent, redirect, PKCE, used; a minute, kept for a day so that a second use is noticed |
| `agent_tokens` | access tokens (hash, end) and refresh tokens (hash, used) of a connection, each with the refresh token that it came from. Used ones go after 90 days |
| `agent_wishes` | program, action, reason, when, refused. A yes deletes it |

`bundles` gets a column: the newest format that the program has asked for.

Everything hangs on the account and on the program with foreign keys; only `agents` and `agent_limits` are in the backup. A restore ends every connection and
keeps keys that were not ended after the backup. A key that was changed or got a new secret since is deleted and listed as lost: idp cannot know which
secret is the right one.

## Threats touched

T32 (an agent changes rights), T48 (a registration makes idp do something), T13 and T14 (the consent page), T10 (guessing: a secret has 256 bits), T29 (hashes only), and new:

- **T56, an app under a false name** asks for a connection: the page names the host of the redirect address and of the document, never the name alone.
- **T57, a stolen refresh token**: rotates, a second use ends the connection, and so do two that go on from one.
- **T58, a key outlives the theft**: M9, a mail, M11.
- **T59, a program that is broken into uses the keys it sees at others**: a limit for each program, M13.
