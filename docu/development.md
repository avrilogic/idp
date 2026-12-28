# Development

Needs Node from 24 on and Docker for PostgreSQL.
Rust: 1.99 or newer (`rustup update`) and a C compiler for `aws-lc`. On
Windows that means the MSVC toolchain. Once per checkout, in `backend/`:
`rustup override set stable-x86_64-pc-windows-msvc`.

## Run it

```sh
docker compose up -d db mail     # PostgreSQL on localhost:5440, mails on http://localhost:8025
cd webui && npm ci && cd ..
```

Settings for development, as a file `.env` (ignored by git) or in the shell:

```sh
IDP_DATABASE_URL=postgres://idp:idp@127.0.0.1:5440/idp?sslmode=disable
IDP_PLAIN_HTTP=true
IDP_SEALING_KEY_FILE=../sealing.keys
IDP_SMTP_HOST=127.0.0.1:1025
IDP_SMTP_PLAIN=true
IDP_MAIL_FROM=Idp <idp@example.test>
```

```sh
cd backend
cargo run -- seal new-key > ../sealing.keys       # once; ignored by git
cargo run -- tenant create --host localhost:5173 --name Development
cargo run -- account create --host localhost:5173 --email me@example.test --name Me
cargo run -- serve               # API on :8860
```

```sh
cd webui
npm run dev                      # web app on :5173, forwards the API to :8860
```

A program on your machine signs in with `http://localhost:5173` as issuer, once it is
registered with an `http://localhost:…` address ([programs](programs.md)).

`127.0.0.1` and not `localhost` for the database: Windows tries IPv6 first and
waits two seconds for every connection.

The host decides the tenant, so the address in the browser must be the one the
tenant was made with: `http://localhost:5173`, not `127.0.0.1`.

For the whole thing in one binary build the web app first and copy
`webui/build/` into the folder the backend embeds:
`backend/crates/server/dist/`.
The `Dockerfile` does the same.

## Tests

| What | Command | Needs |
|---|---|---|
| rules, stores, adapters, architecture | `cargo test --workspace` in `backend/` | the database; without it the store tests are skipped, with `IDP_TEST_REQUIRE_DB=1` they fail |
| web app: view logic, schemas of the forms, themes, no-fill | `npm test` in `webui/` | nothing |
| passkeys and the content policy in a real browser | `npm run test:browser` in `webui/`, after `npm run build` | also Chrome on this computer (`CHROME` names another place). Not in CI. `IDP_PICTURES=<folder>` keeps pictures of the pages |
| user stories through the contract | `npm run test:api` in `webui/` | the database and `IDP_BIN`, the built backend |
| OpenID Connect as others read it, by hand | `node scripts/conformance/run.mjs` | the database, the built backend, Docker Desktop: [conformance suite](conformance.md) |

Tests use the database `idp_test`. Each store test gets a schema of its
own. The API tests start the backend themselves on a free port and add two new
tenants for every run, `127.0.0.1:<port>` and `localhost:<port>`:

```sh
cd webui
IDP_BIN=../backend/target/debug/idp npm run test:api
```

### Pictures

The pictures of the README and the [user guide](user-guide.md) come out of the browser tests, from a house with invented people:

```sh
cd webui && npm run build
IDP_BIN=../backend/target/debug/idp IDP_PICTURES=<folder> IDP_PICTURE_SCALE=2 IDP_PICTURE_MODE=light \
  npm run test:browser -- guide looks agents notifications
```

What the guide shows of them lies in `docu/images`, cut to what matters and saved as WebP, 1600 pixels wide.

## Generated code

`npm run gen` in `webui/` writes all of it (`scripts/gen.mjs`). Check in what
it changes; CI compares.

- **The contract:** `proto/` is the source; buf comes with the web app's
  packages.

## Themes

`webui/src/themes.css` holds six themes, each light and dark: zinc, petrol,
violet, forest, tabletop, blue. `data-theme` on `<html>` picks one, the class
`dark` its dark side; *Account → How idp looks* sets both and the
browser remembers it. `/themes` shows every component and all themes next to
each other.

- **Another default:** `defaultTheme` in `webui/src/lib/themes.ts` and
  `data-theme` in `webui/src/app.html`. A test checks that they agree.
- **A new theme:** two blocks in `themes.css` with what differs from zinc, one
  line in `themes.ts`. The test demands a contrast of 4.5 for every text.
- **Only one theme:** remove the colours from `webui/src/lib/look/Looks.svelte`.

## Looks

A look is how idp appears beyond its colours: *Pass* (the default), *Ring*, *Plain words*, *Lines*.
`data-look` on `<html>` picks one. Like the theme it is kept in the browser, because the sign-in page
needs it before anybody is signed in; a small script in `app.html` sets it before the first paint.

| Part | Where |
|---|---|
| what all looks share: the way, the map, the timeline, the lists | `webui/src/looks/base.css` |
| what one look changes: type, distances, faces | `webui/src/looks/<look>.css` |
| its mark, the page outside, the top of the account page and of the administration, the small picture in the picker | `webui/src/lib/look/<look>/{Mark,Door,Head,Board,Mini}.svelte` |
| which looks there are | `webui/src/lib/look/looks.ts`, `frames.ts` |

- **Colours come from the tokens of the theme alone**, so every look works in every theme. A look only
  names the theme it starts with.
- **A new look:** a line in `looks.ts` and `frames.ts`, a style sheet imported in `app.css`, five components.
- **Another default:** `defaultLook` in `looks.ts` and `data-look` in `app.html`; a test checks that they agree.
- **Toasts** belong to the look too: the part *What has just been done* in each style sheet.
- **Check it:** `looks.test.ts`, `steps.test.ts`, `notifications.test.ts` and `administration.test.ts` in `webui/tests/browser` go through all looks, colours, light
  and dark, wide and narrow, and name what is too faint, too small, cut off or beside the page.

## shadcn-svelte components

`npx shadcn-svelte add <name>` in `webui/`. Afterwards compare
`git diff package.json`: the tool writes the versions it knows and has put
`tailwind-variants` back to 3 before. A component with a field of its own
needs the no-fill attributes; the test says so.
`native-select` is never added, and no `<select>` written: a choice out of a few is
`webui/src/lib/components/Choose.svelte`, anything more `ui/select`. A test looks for it.
