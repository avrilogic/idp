# Versions

Rule: every dependency is on its newest major version. This page lists the
exceptions and choices that look odd, with the reason. Last checked on
2026-12-18 with `node scripts/deps.mjs outdated` and `audit`.

## Not the newest

| What | Here | Newest | Why | Until |
|---|---|---|---|---|
| TypeScript | 6 | 7.0 | SvelteKit 3.5.2 declares `typescript: ^6.0.0 \|\| ^7.1.0`; 7.0 is left out (`npm view @sveltejs/kit peerDependencies`) | TypeScript 7.1 |

## Looks odd

| What | Why |
|---|---|
| `overrides.runed` in `webui/package.json` | `bits-ui` 2.24 brings `runed` 0.35, whose optional peer is SvelteKit 2. npm would install SvelteKit 2 next to 3, with its known vulnerabilities. The override gives it ours |
| `idp-kit` and `idp-rights` from a registry of their own | They come from the Gitea named in `backend/.cargo/config.toml`, which answers without an account, and not from crates.io |
| `time`, not `chrono` | `chrono` is unmaintained (RUSTSEC-2026-0543, September 2026) |
| TLS on `aws-lc-rs`, not `ring` | rustls deprecated its `ring` provider in 0.23.48 because it has no post-quantum key exchange. Building `aws-lc` needs a C compiler, but no cmake or nasm any more |
| `idp.binpb` is checked in | The Rust build then needs neither buf nor protoc, in the image as little as on a PC |

## Libraries we chose

| For | Choice | Why |
|---|---|---|
| Forms | `sveltekit-superforms` 3 | Errors at the fields, focus on the first wrong one, "changed", double submits: each page had its own part of that |
| Schemas | `valibot` 1, not `zod` 4 | Size in the browser, see below. Both have an adapter in Superforms, and runed takes both |
| Signed tokens | `jsonwebtoken` 12 with `aws_lc_rs` | the crypto library that TLS and sealing use already; the times in a token are checked in the core, with its own clock |
| Passkeys | `webauthn-rs` 0.6 | follows the standard closely, and the checks are not ours to forget. `danger-allow-state-serialisation` is on because the open question lies in the database, in the attempt: any instance may get the answer, and only once. It warns of putting the question into a cookie, which we do not |
| Asking other providers | `reqwest` 0.13 and `jsonwebtoken`, not `openidconnect` 4 | `openidconnect` brings `chrono` and a second set of cryptography (`rsa`, `ed25519-dalek`, `p256`). What we need of it are three requests; the rules about an ID token are a table in the core, tried against an issuer in the tests |
| Codes of an app | `totp-rs` 6 | small; that a code counts once is a rule of ours |
| QR code of an app | `uqr` | no dependencies, and it only says which squares are dark. A picture from the server would be one more thing with a secret in it |
| A program in the tests | `openid-client` 6, `jose` 6 | certified, and not written by us: it finds what we misread in the standard |
| Type | Archivo, Figtree, Bricolage Grotesque, Geist, Inter through Fontsource 6 | one for each look, free and served by ourselves. A browser loads only what the look shows |
| State in the address | `runed`, `useSearchParams` | Reads and writes it through a schema. Further helpers (`Debounced`, `PersistedState`, `resource`) are there when a page needs them |

What a schema library adds to a page with one form of five fields, measured on
2026-12-18 with Superforms 3.1.0 (Vite, minified, gzip; Superforms alone is
16.6 kB):

| | gzip |
|---|---|
| Valibot 1.6.0 | 2.4 kB |
| Zod 4.6.7, `zod/mini` | 6.8 kB |
| Zod 4.6.7 | 25.9 kB |

Use the client adapter (`valibotClient`) with explicit first values, as
`src/lib/form.ts` does. The full adapter derives them through a JSON schema and
costs another 6.4 kB.

Superforms lists all the schema libraries it supports as optional dependencies,
so npm installs `zod`, `joi`, `effect` and others too. They only lie in
`node_modules`; nothing of them reaches the browser, but `npm audit` sees them.
