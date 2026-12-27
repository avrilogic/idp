# Plan: Outposts

**Spec**: [spec.md](spec.md) · **Design**: [outposts](../../docu/outposts.md) · **On the wire**: [contracts/http.md](contracts/http.md) · 2026-12-26

## What is built where

| Repository | What |
|---|---|
| idp, as idp | a module `outpost`: outposts and the hosts they guard; joining with a line; one question by which an outpost learns its hosts; pages under *Administration → Outposts* |
| idp, as outpost | `idp outpost`: the answer for the reverse proxy, the way through the sign-in, a file |
| idp-kit, Rust | nothing. The outpost uses what every service uses: the connection, the provider, the watch |
| a proxy that asks by itself | nothing: it [needs no outpost](../../docu/outposts.md#a-proxy-that-asks-by-itself) |

```mermaid
flowchart LR
    P[nginx, Caddy, Traefik] -->|may this request in?| D
    subgraph outpost [idp outpost]
        D[door] --> S[(state,<br/>one file)]
        G[guide:<br/>asks for its hosts] --> S
        W[for each host:<br/>idp-kit with its watch] --> S
    end
    G -->|/outpost/hosts| I[idp, internal address]
    W -->|sign-ins, events, comparison| I
```

## Decisions

| | Decided | Why, and what not |
|---|---|---|
| P1 | **A protected host is an ordinary program** at idp: `https://<host>/.idp/callback`, proved by a key. A row beside it says which outpost guards it and how | Who may use it, roles, the map, the log, sign-outs, events: all of it exists. Whoever takes the host away removes the program, and its sessions end by the triggers that are there. A list of hosts of its own would need each of these again |
| P2 | **The outpost has one key; each of its hosts has that key at idp** (`client_secrets`) | The token endpoint, events and comparison stay as they are. The outpost can prove itself for its hosts, and for nothing else (FR-408), because no other program knows the key. It is no program itself: there is nothing it could sign in to |
| P3 | A module of its own, not two more files in `provider` | It has an aggregate, tables and rules of its own (free paths, header names). What it needs of programs is adding and removing one, which is a port with two methods. Adding is therefore two transactions; if the second fails, the program is taken away again. **Joining and removing are one**: there an old key must not stay valid |
| P4 | **Joining is [pairing](../012-pairing/spec.md)**: the same line, the same `POST /oauth/register`, the same proof with the key that the outpost made. It says `software_id: idp-outpost`, and then the key in the line has to be one of an outpost | The kit does all of it already, with the fingerprint and lost answers. A program that brings the line of an outpost is refused, and the other way round. The key is open for 15 minutes; there is no choice of time, because whoever joins one sits at the machine |
| P5 | Hosts can be given to an outpost **once it has joined** | A host without a key would be a program that nobody can prove. Anew after a loss: a new line, and with its use the old key ends for all hosts at once |
| P6 | **One question**: "I have 1766570000.7, is there something newer?", which waits up to 25 s, as for rights | A state, not events: nothing to lose, nothing to acknowledge. It holds the hosts, their settings, and of the people who have been there what goes into the headers |
| P7 | People and groups come with that question, **sessions and accounts through the watch** of the kit | The watch has the rule for confirmed sign-ins, for ends and for being cut off, tried with one set of cases. Groups are not in its claims, and headers have to be right at the first request. So the callback asks the question once more before the session opens |
| P8 | The version is counted by idp when it is asked: it keeps a hash of what it said last | As P2 of 002: nobody can forget to count, whatever changed. Epoch and version only go up; the outpost takes nothing lower (T23) |
| P9 | **Free is only a path that needs no cleaning.** Decoded once; then no `.`, `..`, empty segment, `;`, `\`, encoded `/`, `\` or `%`, control character, broken escape. Anything else needs a sign-in | FR-406 asked for the cleaned path. `/admin/../health` cleaned is `/health`, but an app that takes the first segment first sees `/admin`. Whoever refuses to clean cannot clean differently from the app |
| P10 | **Two addresses for the proxies**, `/auth/nginx` and `/auth/forward`, each reads only its own headers, and each header once | Caddy and Traefik send `X-Forwarded-*`, nginx has to be told, and says `X-Original-URL`. One address that takes both would believe the header that a browser smuggled in beside the other |
| P11 | nginx gets 401 with where to sign in, Caddy and Traefik get the redirect itself. A request that is not a page (`Sec-Fetch-Mode` not `navigate`) gets 401 without a redirect | nginx passes no body and no `Location` of a sub-request on; the others pass on everything. A redirect in answer to a script leads it to another origin, and the app sees a riddle |
| P12 | Pages for people live below `/.idp/` on each host, the answers for proxies outside | The proxy passes `/.idp/` on without asking. If the answer was there, a browser could ask in the name of the proxy |
| P13 | Header names: `X-Idp-User`, `-Name`, `-Email`, `-Groups`, `-Id`, `-Assertion`, and for each of the first four one more that the app is used to. **All are in every answer**, empty if there is nothing | A proxy that copies what is there and leaves what is missing would let the client's own through |
| P14 | The assertion is signed with a second key of the outpost, which it changes at every start. Address: `https://<host>/.idp/keys` | The key that idp knows signs nothing else, so that nobody takes one for the other |
| P15 | State: one JSON file, written beside and renamed. Sessions by the hash of their cookie. **Trips are in memory only** | What is on the way for 15 minutes may be lost at a restart: people begin again. In the file anybody without a session could make it grow |
| P16 | A host can say that it is **sensitive**: it closes after 15 min without idp, instead of 24 h | The rule has two limits, and an app without a login of its own cannot say itself which of its pages are the sensitive ones |

## Tables (`0020_outposts.sql`)

| Table | |
|---|---|
| `outposts` | name, hash of the open line, public key, when it joined and asked last, version and hash of what it was told |
| `outpost_hosts` | which program it guards for which host, free paths, header names, whether sensitive. One host once per tenant |

Both are in the backup. An open line is ended by a restore (T49).

## Threats touched

T20 (stolen), T21 (cut off), T22 (forged headers), T23 (old state), T7 (return address), T46 (false idp).

## Not in this phase

Rules for a host (from which network, how strongly signed in): a host has no manifest, so there is only "may use it". Linking outposts, a signed answer: only when a site needs it.
