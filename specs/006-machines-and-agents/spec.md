# Feature Specification: Machines and agents

**Created**: 2026-12-24 · **Status**: built in 1.0.0, [plan](plan.md) · **Needs**: 004

Without this every service issues keys of its own, or is an OAuth server of its own for agents. Each works, none knows
of the others. Background: [accounts](../../docu/accounts.md#machines-and-agents).

## User Stories

1. **(P1)** Jean makes one key for an agent, for two services, read only, 90 days. **Accepted when** both services accept it, writing is refused, and
   it ends with his account within 2 s.
2. **(P1)** claude.ai connects through idp to a service with an MCP server. **Accepted when** the consent page names agent, service and rights, and Jean ends the connection
   under *Account → Keys and agents*.
3. **(P2)** A program asks idp "may X do Y?" over AuthZEN. **Accepted when** the answer equals the one of the kit for the shared cases.
4. **(P2)** An agent that lacks a right proposes the change, and a person applies it.

## Requirements

| | Requirement |
|---|---|
| FR-501 | Service accounts with an owner; keys as `idpk_<id>_<secret>` with a checksum, stored as hash, always for named services. A key ends on the day that its owner chooses, 90 days to begin with, or has no end if they say so; an app that connects itself ends after a year at most ([changed 2026-12-28](plan.md#decisions)) |
| FR-502 | Rights = the owner's **and** the key's limit. `person_only` never. A key cannot make keys or give rights (T32) |
| FR-503 | Services check keys by a synced list of hashes, as sessions, not by asking each time |
| FR-504 | OAuth for MCP: authorization server metadata, clients known by their metadata document, without registration ([M7, M19](plan.md#decisions)); consent page; refresh tokens rotate, reuse ends the connection |
| FR-505 | Every audit entry says "Jean (agent: name)" |
| FR-506 | Existing keys of services stay valid until their end; services stop issuing own ones one by one |
| FR-507 | AuthZEN Authorization API 1.0, single and batch, for registered services only |

**Not here**: keys for people instead of signing in; connections of apps without an end.
