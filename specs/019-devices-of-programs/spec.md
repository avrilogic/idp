# Feature Specification: Devices of programs

**Created**: 2026-12-31 · **Status**: built, not released yet · **Needs**: [017](../017-settings-of-programs/spec.md), and in the programs idp-kit 1.6

**Input**: a program can show its news on phones and browsers as well, also when no page is open. Which kinds it shows there is one more choice, and it stands on the page of idp beside the others.

[Plan](plan.md), [on the wire](../017-settings-of-programs/contracts/channel.md#devices). In the examples *Field Notes* shows news on devices, *Digest* does not, and Ada uses both.

## In short

- The page of idp gets a third column for a program that has it: **on devices**. For all others nothing changes.
- **Signing a device up stays in the program.** A browser asks its person for each address by itself, so idp cannot do it for Field Notes. The page says how many devices are signed up, and leads there.
- idp learns nothing about a device but how many there are: no name, no address of one.

## User Scenarios & Testing

### User Story 1 - One choice more (Priority: P1)

1. **Given** Ada has signed up her phone and her laptop in Field Notes, **When** she opens Field Notes on the page of idp, **Then** a switch *on devices* stands at each kind, and a line says that she has 2 devices there.
2. **When** she switches it on for *Comments*, **Then** Field Notes shows comments on both from that moment, and its own page says the same.
3. **Then** the log of idp says "comments: on devices", by whom, and from where.

### User Story 2 - No device yet (P1)

1. **Given** she has signed up none, **Then** the switches are there, and the line says that no device is signed up yet, with a link to the page in Field Notes.

### User Story 3 - A program without devices (P1)

1. **Then** Digest looks as before: no column, no line.
2. **Given** a program with an older kit, **Then** the same.

### User Story 4 - What must not be silent (P1)

1. **When** somebody asks Field Notes over idp to keep what guards the account off the devices, **Then** Field Notes refuses, as on its own page.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-1901 | A program says with its answer whether it has devices, how many this person has signed up, and which kinds they show | US1.1, US3 |
| FR-1902 | Changing it is a question of its own (`AskPush`). The page offers it only where the program has said that it has devices; an older kit leaves the question without an answer, so nothing looks done that is not | US1.2, US3 |
| FR-1903 | The program decides, by the rule of its own page (FR-1707), and the change stands in the log (FR-1708) | US1.3, US4 |
| FR-1904 | What a program says about devices is cut to what is shown: a number up to 99, and a switch only if it has devices (T66) | a program that lies |

## Not here

- **Devices of idp itself.** What idp tells comes at the bell and by mail. If it shall come to devices as well, idp needs a list of its own.
- **One device for all programs.** Then the texts of all programs go through idp ([017, *Not here*](../017-settings-of-programs/spec.md#not-here)).
