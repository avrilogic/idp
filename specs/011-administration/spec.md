# Feature Specification: An administration one likes to open

**Created**: 2026-12-25 · **Status**: built in 1.0.0 · **Needs**: 001, [010](../010-looks/spec.md)

**Input** (Jean, 2026-12-25): "See whether you can make the administration a bit prettier as well." And: policies cannot be
managed yet, "we still lack that".

[Plan](plan.md)

**The idea:** the administration gets the same parts as the account page, so it wears all four looks. It opens with the answer to "is all
well?", and shows on one map who may use what. That map is also where a group is let into a program. Roles and policies inside a
program stay with [004](../004-permissions/spec.md).

## User Scenarios & Testing

Ada administers; Bob is one of the people; *family* is a group; KataLab stands for any program.

### User Story 1 - Is all well? (Priority: P1)

1. **When** Ada opens *Administration*, **Then** one line says that everything works or how many things need her, with the numbers of people,
   groups and programs.
2. **Given** the last backup was left out, or no mail server is set, **Then** it is named there with what to do, and leads to *Health*.
3. **Given** there is only one administrator, or a program nobody may use, **Then** it stands under *Worth a look*; the first line still says that
   everything works.
4. **Then** the last things that happened stand beside it.

### User Story 2 - Who may use what? (Priority: P1)

1. **Then** a map shows every group as a line and every program as a station; a stop means "may use it". *Everybody* and *single people* are lines, too.
2. **When** Ada presses the empty place of *family* below KataLab and confirms, **Then** the group may use it, without another page.
3. **When** she presses a stop of a group and confirms, **Then** the group may not any more; whoever has no other way in is signed out there.
4. **Given** a phone, or more than the map can hold, **Then** the same is there as a list by program.

### User Story 3 - The pages (Priority: P2)

1. **Then** people have a face, groups show the programs they open, programs their sign, the log its days, health its state in colour.
2. **When** Ada opens Bob's page, **Then** each thing she can do says what it does before she presses it.
3. **Then** every page works at 360 px without pushing anything sideways, in every look and colour.

### Edge cases

- No program or no group yet: no empty map, but the way to add one.
- Somebody else changed the program in the meantime: refused as before, and the map shows how it is now.
- More than 200 people: the number says "over 200".

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-1101 | What needs somebody is worked out by one function from the answers there are already; the backend stays as it is | unit test: each rule once, and nothing to say |
| FR-1102 | The map is worked out by one function without a page around it | unit test: groups, everybody, single people, too many |
| FR-1103 | A change on the map is the same call as on the program's page, with the version it was read with, and is asked for first | browser test: let in, keep out |
| FR-1104 | Contrast, size, nothing cut off or beside the page, as in FR-1007 | browser test over all pages, looks, colours, 360 px and 1280 px |
| FR-1105 | What only one look has is a fifth part, `Board`; no page asks which look it is | `frames.ts` |

Threats touched ([threat model](../../docu/threat-model.md)): none new. The map needs the same proof as every call of an administrator.

## Not here

| | Where |
|---|---|
| Roles, policies with conditions, "why not?" | [004](../004-permissions/spec.md) |
| Who uses a program how often | later: needs a memory of its own |
| Photos of other people | they belong to their owner; administrators see the initial |
