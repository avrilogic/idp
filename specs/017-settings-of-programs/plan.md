# Plan: Settings of programs, in one place

**Date**: 2026-12-29 | **Spec**: [spec.md](spec.md)

## Summary

New are one service of the contract that programs open themselves (`ChannelService`), a table of who can be asked what, one of addresses for programs, one column for the language, and the page. The kit gets a package `channel` in Go and in Rust.
A program answers with what it has: its notification module does not change, it gets a second door.

| Repository | What |
|---|---|
| idp | contract, hub, use cases, page |
| idp-kit, Go and Rust | keeps the channel, hands questions over, takes refusals back |
| starter template, then each service | twenty lines: which account, which words |

## Which way

| | Works without an open door at the program | Live | New parts | |
|---|---|---|---|---|
| **A two-way stream of Connect RPC that the program opens** | yes | yes | one method; HTTP/2 is there | **taken**. It is what the services speak anyway, and carries later questions as well |
| Long polls as for events, with a second endpoint for answers | yes | yes | two endpoints and a form of our own | works, but it would be a home-made stream |
| idp calls the program | no | yes | a list of addresses, a door in each program | against idea 4 of the design |
| The browser asks each program | yes | yes | CORS and a session in each | a page at idp would depend on cookies of others |
| idp keeps a copy and sends changes | yes | no | a queue, and an answer to "who is right?" | the settings would have two homes |

**Events stay where they are.** Signing out is a standard (Shared Signals), survives a restart of either side, and must not depend on something new.

## Decisions

| Question | Taken | Why |
|---|---|---|
| Name | *channel* | *line* is the text that connects a program |
| Where the contract lives | `proto/idp/v1/channel.proto`, with `ways.proto` for the words that both services use; idp-kit has copies | the contract is idp's. A package of its own for the file would tie the versions of both together |
| Scope | one of its own, `channel` | a token that opens it does nothing else |
| Several copies of a program | each opens one; idp asks the newest | they share a database, so any of them can answer |
| Two instances of idp | only the one that writes serves programs, so the channels are where the pages are | nothing to share |
| Address for a program | as `email`, in place of the primary one | every program that follows idp's `email` follows it without a change. A claim of its own would need a change in each |
| For which programs | those with an event stream | they know people by `sub` (the kit does), and hear of the change |
| Where it is stored | `program_addresses`, not `client_accounts` | those rows go when a program does not name an account; a wish of the person should not |
| Language | `accounts.language`, a tag such as `de` or `pt-BR` | OpenID Connect has `locale` for it |

## Parts

**idp**

| | |
|---|---|
| `core/notification/programs.rs` | the use cases: which programs, ask, choose. Ports: `Programs` (who uses what), `Asks` (over the channel). What a program says goes through one function that cuts and checks |
| `core/account` | language; address for a program, with a fresh sign-in as `set_mail_address` |
| `server/channel.rs` | the hub: channels by program, questions by number, beats, the end. It knows no protobuf |
| `server/notification/rpc.rs` | `ChannelService` (`Door`) and the calls of the page: what is protobuf stays at the edge |
| Migration 0026 | `channels` (what a program can be asked, last heard), `program_addresses`, `accounts.language`; `known_accounts` with both |
| `proto` | `channel.proto`, `ways.proto`; `NotificationService`: `ListOwnPrograms`, `GetProgramWays`, `ChooseProgramPreset`, `ChooseProgramWay`; `AddressService.SetProgramAddress`; `MeService.SetLanguage` |
| Page | one entry each for idp and the programs, one of them open; `?of=` in the address |

**idp-kit**: package `channel`: `Keep(ctx, idp, Program{Notifications: …})`. `Person.Language` and `Claims.Language`.

## Threats

T66 a program lies about its settings, or tries to put a link into idp's page. T67 somebody at an open session makes all programs silent, or leads their mails elsewhere. T68 a channel stays open for a program that is gone.
All in [threat-model.md](../../docu/threat-model.md).
