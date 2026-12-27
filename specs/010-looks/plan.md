# Implementation Plan: A face for idp, in four looks

**Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

## Summary

The pages stay; their frame is new. Every page outside goes through one component `Door`, every part of the account page through one
component `Section`. A look answers four questions: which style sheet, which mark, which door, which head. The backend learns five small
things for it.

```mermaid
flowchart LR
    P[sign in, open an account,<br/>way back, problem …] --> D[Door]
    A[account] --> H[Head]
    A --> S[Map, timeline, lists, picker]
    D --> R[Route]
    D -. look .-> D1[Pass / Ring / Words / Lines]
    H -. look .-> H1[Pass / Ring / Words / Lines]
```

## Decisions

| Question | Taken | Why, and what not |
|---|---|---|
| How does a look change type and shape? | `data-look` on `<html>`, one style sheet each with variables and few rules, as `data-theme` does for colours | works before the first paint and for shadcn's parts, too. Not four sets of components: that would be four apps to maintain |
| Where is the choice kept? | in the browser, like the theme | the sign-in page has to know it before anybody is signed in |
| Look and colour | two choices; each look has a colour it starts with | six themes work in four looks, checked by script |
| Who tells the name of the program? | `VisitService.LookAtRequest`, public, with the `request_uri` | `provider` knows requests, `account` does not; so it cannot be part of `BeginAttempt`. It runs beside it, so nobody waits longer |
| Checking a code early | `JoinService.CheckJoinCode` counts a try, and takes it back if the code was right | the count stays the only guard; no state "was right once" that could be used by somebody else |
| Where is the photo? | table `photos`, read by a call of its own, shown as `data:` | the account is loaded with every call, the photo is needed on one page. No address of its own: nothing to guess, nothing to cache wrongly, no upload that a browser opens as a page |
| Making the photo small | in the browser, by drawing it anew | nothing of the camera stays in it (place!), no image library on the server |
| Icons of programs | a name out of a list in the web app; the server checks its letters only | no upload, no foreign logos |
| Fonts | Archivo, Figtree, Bricolage Grotesque, Geist through Fontsource, beside Inter | self-hosted, free; browsers load a font when a text uses it |

Complexity Tracking: nothing deviates from the constitution.

## Contract

| | |
|---|---|
| `VisitService.LookAtRequest(request) → name, icon` | public. `not_found` if it is over or another browser's |
| `JoinService.CheckJoinCode(code_id, code)` | public. `invalid_argument` wrong, `aborted` over |
| `MeService.SetName(name)` | signed in |
| `MeService.GetPhoto() → photo`, `SetPhoto(photo)` | signed in; an empty one removes it |
| `Me.created_at`, `Visit.program_icon`, `Settings.icon`, `Entry.program_name` | new fields |

Database: `0012_looks.sql` with `photos (tenant_id, account_id, data)` and `clients.icon`.

## Web app

| | |
|---|---|
| `src/lib/look/looks.ts`, `look.svelte.ts` | the list; what is chosen |
| `src/looks/{base,pass,ring,words,lines}.css` | what they share, and one each |
| `src/lib/look/frames.ts` | which parts a look has; no page asks for the look itself |
| `src/lib/look/{Door,Head,Route,Tile,Person,Section,Looks}.svelte` | the frame parts and the picker |
| `src/lib/look/<look>/{Mark,Door,Head,Mini}.svelte` | what only one look has |
| `src/lib/account/map.ts`, `lanes.ts`, `Map.svelte` | the map, across and upright |
| `src/lib/account/CodeInput.svelte` | eight digits in one plain field. The one of `bits-ui` lost a digit when a whole code came at once, as phones offer it |
| `src/lib/account/Timeline.svelte`, `Profile.svelte` | the timeline; name, photo and addresses |
| `src/lib/look/icons.ts` | the icons programs can have |
