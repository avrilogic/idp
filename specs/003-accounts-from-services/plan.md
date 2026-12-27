# Plan: Accounts from services

**Spec**: [spec.md](spec.md) · **Design**: [services](../../docu/services.md) · **On the wire**: [contracts/http.md](contracts/http.md) · 2026-12-26

## What is built where

| Repository | What |
|---|---|
| idp | typing a password and changing it through a program; a move and a separation as a page between sign-in and code; *administrative* anywhere counts |
| idp-kit, Go and Rust | typing, changing, moving, separating; a password type that cannot be printed; the test idp learns all of it |
| starter-template, both backends | `kept_by` beside the account, the pages, `create-admin --for`, *take all accounts back* |

## Decisions

| | Decided | Why |
|---|---|---|
| A1 | A typed password makes **a session at idp whose token nobody gets**, bound to one program | Everything that ends a sign-in works as it is: the list, a new password, a suspension, foreign keys. Nobody can use it to get in anywhere else, because nobody has it. A second kind of service session without a session above it would need its own way through all of these |
| A2 | A move and a separation are **ordinary requests with a purpose**, pushed by the program. idp puts a page before the code, and names the purpose in the ID token | The browser's binding, one use, 15 minutes, the way back and the announcement are there already. An idp that does not know the purpose cannot do harm: the kit looks for it in the token |
| A3 | The hash that comes with a move is kept beside the request, **sealed**, and taken over only when its password was typed at idp | T18, T25, T29 |
| A4 | Both are **off** until an administrator allows them for a program | Typing makes the program see passwords; moving lets it bring people in although accounts are by invitation |
| A5 | Whoever moves in **may use the program** from then on | Somebody has an account there already; the administrator has allowed the moves. Roles do not come along |
| A6 | **idp's mail goes out before the code** of a separation. idp forgets the connection when a comparison no longer names the account | The mail is what tells the owner about a thief, so it must not depend on the program. And nothing is lost if one of two calls fails |
| A7 | Somebody is administrative if they administer idp, **have a role with an action that manages**, or a program says so in its comparison | Programs that take their rights from idp need to report nothing |
| A8 | What a program says about a Google account is not even transmitted | It would be a hint at best, and the person signs in with Google at idp anyway (US2.6) |
| A9 | Changing the password works with the current password only, never with a code | It is for plain accounts alone |

## Tables (`0019_accounts_from_programs.sql`)

| Column | |
|---|---|
| `clients.may_type`, `clients.may_move` | what an administrator allowed |
| `accounts.only_here` | *only sign in here* |
| `sessions.client_id` | the one program such a session is for |
| `failures.client_id` | wrong passwords through a program |
| `requests.offered_hash`, `requests.agreed` | the sealed hash; who said yes on the page |
| `codes.purpose` | goes into the ID token |
| `client_accounts.administrative`, `streams.kept_there` | what the program reported |

## Threats touched

T18 (a program sees what is typed), T19 (guessing through a program), T20, T25 (a move brings in what is wrong), T38 (leaving idp's reach), T9, T10, T11, T16.
