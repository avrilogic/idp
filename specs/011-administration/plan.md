# Implementation Plan: An administration one likes to open

**Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

## Summary

Web app only. The pages under `/admin` leave their cards and use what the account page is made of: `Section`, `Row`, `Person`, `Tile`, the
timeline and the lines of the map. A look adds one part, `Board`, the top of the first page.

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| Where do the numbers come from? | the lists there are already, asked for together | no new call and no new right. With more than 200 people it says "over 200" |
| What needs somebody? | `lib/admin/state.ts`, a function over the answers | testable without a page; the words are those of *Health* |
| Navigation | a column at the side, on a phone all seven in two rows | nothing hidden behind a button, nothing to push sideways |
| Changing access on the map | `SetAccess` with the version from `ListPrograms` | the call is made for it; a second way to write would be a second truth |
| Is it a policy editor? | no | it says who may use a program at all. What they may do in it needs manifests (004) |

Complexity Tracking: nothing deviates from the constitution.

## Web app

| | |
|---|---|
| `src/lib/look/<look>/Board.svelte`, `frames.ts`, `way.ts` | the top of the first page, one per look |
| `src/lib/admin/state.ts`, `access.ts` | what needs somebody; the map |
| `src/lib/admin/AccessMap.svelte` | the map, and the list for narrow places |
| `src/routes/admin/+page.svelte` | the first page |
| `src/looks/base.css` and the four others | navigation, page heads, cards, days of the log |
