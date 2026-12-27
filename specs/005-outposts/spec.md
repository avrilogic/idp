# Feature Specification: Outposts

**Created**: 2026-12-24 · **Status**: built in 1.0.0, [plan](plan.md) · **Needs**: 002; better after 004 and [013](../013-instances/spec.md)

**Input**: "built-in outposts, and outposts that can be linked and then work as a cache, too; master and slave with a read cache, or
a distributed ledger per user"

Design and comparison: [outposts](../../docu/outposts.md).

## User Scenarios & Testing

### User Story 1 - An app without a login (Priority: P1)

1. **Given** a protected host, **When** Ada opens it without a session, **Then** she signs in at idp and lands on the page she wanted.
2. **Given** she may not use it, **Then** a page of idp says so.
3. **Given** she sends `X-Idp-User: jean` herself, **Then** the app sees `ada` (T22).
4. **Given** idp is away, **Then** she goes on for the agreed time; a new person gets "the identity service is away".
5. **Given** the outpost is off, **Then** an error of the proxy, never the app.

### User Story 2 - Leaving another provider (Priority: P1)

1. **When** a host that another provider guards, authentik for example, is changed to idp, **Then** it works after the reload, and changing back works, too.

### User Story 3 - An outpost is stolen (Priority: P1)

1. **When** Jean removes it, **Then** its sessions end, it gets no more events, and nobody can sign in through it.
2. **Given** its disk, **Then** it holds no password hash, seed, signing key, and nothing about hosts it does not guard (T20).

### User Story 4 - idp's machine dies

Moved on 2026-12-26 to [013, two instances](../013-instances/spec.md), user stories 3 and 4.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-401 | `idp outpost`: the same binary, state in one file, uses the Rust kit like any service | |
| FR-402 | Joins with a code that works once for 15 min and carries the fingerprint of idp's CA; makes its key itself; the admin assigns hosts | another server under idp's internal name is refused |
| FR-403 | Each host: own client, own redirect address, own `__Host-` cookie | a cookie copied to another protected host is refused |
| FR-404 | Endpoint for auth requests as nginx, Caddy and Traefik send them; answers in under 5 ms from memory | measured with 10,000 sessions |
| FR-405 | `X-Idp-Assertion`: JWT for this host, 60 s, signed by the outpost, its public key at a fixed address | |
| FR-406 | Free paths exact or as prefix, on the decoded path. A path that would have to be cleaned is not free: the app might clean it in another way | `/health/../admin`, `%2e%2e`, double slashes |
| FR-407 | Return address only on the same host | |
| FR-408 | The outpost's rights at idp: read what its hosts need, end its own sessions | trying anything else is refused |
| FR-409 | moved on 2026-12-26: the standby is the second instance of [013](../013-instances/spec.md) (FR-1301 to FR-1316) | |
| FR-410 | An outpost finds idp at both addresses of its internal name | a hand-over of 013 is not noticed behind it |

**A proxy that asks for the sign-in itself**, as edgegate does, the author's reverse proxy, needs no outpost: it is one ordinary program of idp ([why](../../docu/outposts.md#a-proxy-that-asks-by-itself)).
What is asked of an outpost here should hold there, too: 3 s limit, closed on failure, identity headers removed on every host.

## Success criteria

- Every host that another provider guarded is moved, and that provider is off for a month without being missed.
- Chain of outposts: only if a site needs it; then its own spec.
