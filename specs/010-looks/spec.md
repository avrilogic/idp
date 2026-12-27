# Feature Specification: A face for idp, in four looks

**Created**: 2026-12-25 · **Status**: built in 1.0.0 · **Needs**: 001

**Input** (Jean, 2026-12-25, in short): of four drafts all please; *Pass* is the clearest, so start with it. From *Lines* come the map of
where one is signed in and when, the timeline, and at the sign-in to see where one goes. All four shall be there to choose from, with the
same functions.

[Plan](plan.md)

**The idea:** one structure, four looks. Forms, the way, the map, the timeline and the lists are the same in every look. A look brings
its type, its colours to start with, the picture at the door and the top of the account page, and nothing that has to be learned anew.

## User Scenarios & Testing

Ada is a person, KataLab stands for any program.

### User Story 1 - She sees where she goes (Priority: P1)

1. **Given** KataLab sent Ada to idp, **When** she sees *Sign in*, **Then** the page shows the way: she, idp, KataLab, and the button says
   *Continue to KataLab*.
2. **Given** she opens an account, **Then** the way shows the steps address, code, name, and KataLab at the end; what is done is marked.
3. **Given** she came by herself, **Then** the way ends at *Your account*.
4. **Given** the request of KataLab is over, or is another browser's, **Then** no name is shown, and signing in works.
5. **Given** a wrong code, **Then** she learns it at the step of the code, before she has thought of a password.

### User Story 2 - She sees where she is signed in (Priority: P1)

1. **Given** Ada is signed in with three browsers at five programs, **When** she opens *Account*, **Then** a map shows each browser as a line,
   each program as a stop, and at every stop since when.
2. **When** she presses a stop and confirms, **Then** she is signed out of that program there, and the stop is gone.
3. **Given** a phone, **Then** the map stands upright and nothing has to be pushed sideways.
4. **Given** more than the map can hold, **Then** it shows those used last and says how many are missing; the list shows all.
5. **Given** she reads with a screen reader or prefers a list, **Then** the same is there as a list, with the same buttons.
6. **Given** she is signed in to no program, **Then** there is no empty map but the list of browsers.

### User Story 3 - She knows what happened (Priority: P2)

1. **When** Ada opens *Account*, **Then** a timeline shows the last things, newest first, with time and network address, programs by their name.
2. **Given** somebody failed to get in, **Then** that entry stands out and leads to where the password is changed.

### User Story 4 - It is hers (Priority: P2)

1. **When** Ada chooses another look, **Then** the page changes at once, without loading anew; the browser remembers it, also on the
   sign-in page and before the first paint.
2. **Given** she never chose a colour, **When** she changes the look, **Then** it comes in its own; **given** she did, her colour stays.
3. **When** she changes her name, **Then** programs hear it with the next sign-in.
4. **When** she chooses a photo, **Then** it is cut to a small square in her browser, without what a camera writes into it, and stands in every look.

### User Story 5 - Programs have a sign (Priority: P3)

1. **Given** an administrator chose an icon for KataLab, **Then** the way and the map show it. Without one there is the first letter, in a
   colour that stays the same.

### Edge cases

- Nobody is protected yet: every look says what is missing, none says "safe".
- Long names, long addresses and 80 characters of a program's name do not break a page 360 px wide.
- `prefers-reduced-motion`: nothing moves. No motion runs longer than 4 s in any case.
- A look the browser remembers and idp no longer has: the default one.

## Requirements

| | Requirement | Accepted when |
|---|---|---|
| FR-1001 | Who waits is told by the server from the stored request of this very browser, never read from the address | API test: another browser, a made-up and a used request get no name |
| FR-1002 | A code can be checked before the account is opened. Right ones cost no try, wrong ones count as before, five in all | API test: four wrong, one right, then opened; six wrong: over |
| FR-1003 | Name and photo belong to the account and are changed by its owner. A photo is JPEG, PNG or WebP of at most 200 kB, never served under an address of its own, and goes with the account | store, rule and API test |
| FR-1004 | A program has an icon out of a fixed list, or none | rule test; the page falls back to the letter |
| FR-1005 | Entries of the log that concern a program name it | API test |
| FR-1006 | The map is worked out by one function without a page around it | unit test for one, three and nine browsers |
| FR-1007 | All text of all looks and colours has a contrast of 4.5 (large text 3), light and dark | script over the built pages |
| FR-1008 | Nothing is loaded from elsewhere; a font is loaded only by the look that uses it | content policy stays as it is |
| FR-1009 | A new look is one entry in a list, one style sheet, one door and one head. No page asks which look it is | code: `look` appears in the frame parts only |

Threats touched ([threat model](../../docu/threat-model.md)): T10 (a second place to try codes: the same count), T13 (the name of a program
on the sign-in page comes from the request that belongs to this browser), T24 (one new table), T26 (photo and icon are input). No new one.

## Success criteria

- At the sign-in, one look answers "where do I go?"; in the account, one look answers "where am I signed in, since when?".
- The page to sign in is there as fast as before: no call more before the form can be used.
- Changing the structure changes one place, not four.

## Not here

| | Where |
|---|---|
| A default look per tenant | later: the page must know it before the first paint, so it has to come with `index.html` |
| The photo for programs (`picture`) | later: it needs an address that programs can read, and Ada's yes |
| Opening a program from the map | later: idp does not know the start page of a program |
| Programs used once, but not signed in now | later: needs a memory of its own |
| Own looks for the pages under `/admin` | they take type and colours of the look, and stay as they are built; since then: [011](../011-administration/spec.md) |
