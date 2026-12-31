# Plan: Devices of programs

**Date**: 2026-12-31 | **Spec**: [spec.md](spec.md)

## Decisions

| Question | Taken | Why |
|---|---|---|
| A field more in `AskWay`, or a question of its own | a question, `AskPush` | an older kit would drop the field and change the rest: the page would say *done*, and nothing had happened. A question that it does not know it leaves without an answer |
| In the kit: a field more in `Way` and `Ways`, or functions of their own | functions, with an answer for programs that have none | in Rust a new field in a public type breaks every program that fills it in |
| Threats | none new. T66 and T67 hold for the switch as for the others | whoever sits at an open session can make a program quieter, as before; signing up a device happens in the program, which has to tell its person |

## Parts

| | |
|---|---|
| `proto` | `channel.proto`: `AskPush`; `ProgramWays.with_push` and `devices`; `ProgramWay.push`. `NotificationService.ChooseProgramPush` |
| `core/notification/programs.rs` | `Ask::Push`; what a program says about devices goes through `checked` like the rest |
| Page | `WaysForm`: a third column if the place has one. `OfProgram`: the line about the devices |
| idp-kit 1.6 | `Devices`, `Notifications::devices` and `choose_push`; in Go the interface `WithDevices` |
| Tables | none |
