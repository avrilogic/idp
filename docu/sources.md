# Sources

Read or looked up on 2026-12-24. "Partly" means that long documents were read in the sections used here.

## Standards

| Document | State | Used for |
|---|---|---|
| [OAuth 2.1, draft-ietf-oauth-v2-1-16](https://www.ietf.org/archive/id/draft-ietf-oauth-v2-1-16.txt) | draft, 2026-09-03 | base rules |
| [RFC 9700, OAuth security best practice](https://www.rfc-editor.org/rfc/rfc9700.html) | BCP 240, 2025; partly | exact redirects (2.1), PKCE (2.1.1), no password grant (2.4), keys instead of secrets (2.5) |
| [RFC 9126, pushed requests](https://www.rfc-editor.org/rfc/rfc9126.html), [RFC 9207, `iss` in the answer](https://www.rfc-editor.org/rfc/rfc9207.html) | standards | start of a sign-in |
| [FAPI 2.0 Security Profile](https://openid.net/specs/fapi-security-profile-2_0-final.html) | final, 2025-02-22; partly | 5.3.2: pushed requests, `private_key_jwt` with the issuer as audience, codes of at most 60 s, a pushed request counted as used when the code is made and not when the page loads. We take these parts, not sender-constrained tokens, because our access tokens reach idp's own API only |
| [Shared Signals Framework 1.0](https://openid.net/specs/openid-sharedsignals-framework-1_0-final.html) | final, 2025-08-29; partly | streams, verification, status |
| [CAEP 1.0](https://openid.net/specs/openid-caep-1_0-final.html) | final, 2025-08-29 | `session-established` (3.6), `session-revoked` (3.1), `credential-change` (3.3) |
| [RISC 1.0](https://openid.net/specs/openid-risc-1_0-final.html) | final, 2025-08-29 | `account-disabled`, `-enabled`, `-purged` |
| [RFC 9470, step-up authentication](https://www.rfc-editor.org/rfc/rfc9470.html) | standard; partly | the name and the idea: `acr_values` and `max_age` when more is needed |
| [RFC 8417, security event tokens](https://www.rfc-editor.org/rfc/rfc8417.html) | standard | `txn`, `jti`, no `exp`, `typ` |
| [RFC 8936, delivery by polling](https://www.rfc-editor.org/rfc/rfc8936.html) | standard | long poll, acknowledgement, `setErrs`. Allows repeated delivery and promises no order: the numbers are ours |
| [Back-channel logout 1.0](https://openid.net/specs/openid-connect-backchannel-1_0.html) | final | finished software; section 2.5 on not repeating |
| [RFC 7662, introspection](https://www.rfc-editor.org/rfc/rfc7662.html) | standard | section 4: caching against freshness |
| [CIBA 1.0](https://openid.net/specs/openid-client-initiated-backchannel-authentication-core-1_0.html) | final, 2021 | compared, not used |
| [OAuth 2.0 for First-Party Applications, draft 04](https://datatracker.ietf.org/doc/draft-ietf-oauth-first-party-apps/) | draft, 2026-07-01, waiting for write-up | password typed in a service: `insufficient_authorization`, `redirect_to_web` (5.2.2). Written for native apps, and only where a redirect causes problems (1, 1.1): we go further |
| [AuthZEN Authorization API 1.0](https://openid.net/specs/authorization-api-1_0.html) | final, 2026-01-11 | asking for a decision from outside: the form of question and answer, several at once with their defaults, `X-Request-ID` ([contract](../specs/006-machines-and-agents/contracts/http.md#authzen)) |
| [MCP, authorization](https://modelcontextprotocol.io/specification/draft/basic/authorization) | version of 2026-07-28, read on 2026-12-26 | what apps of agents expect: metadata documents before registration, `resource`, `iss` in every answer, what the program itself has to serve |
| [Client ID metadata documents](https://datatracker.ietf.org/doc/draft-ietf-oauth-client-id-metadata-document/) | draft; version 01 read on 2026-12-26, the MCP text names 03 | an app is known by the address of its document: `client_id` equal letter by letter, no redirects, 5 kB, never from the inside, its host on the page |
| [RFC 8414, metadata of an authorization server](https://www.rfc-editor.org/rfc/rfc8414.html), [RFC 9728, of a protected resource](https://www.rfc-editor.org/rfc/rfc9728.html) | standards; as the MCP text uses them | how an app finds `<issuer>/agents`, and from the program to it |
| [RFC 8707, resource indicators](https://www.rfc-editor.org/rfc/rfc8707.html), [RFC 7009, revocation](https://www.rfc-editor.org/rfc/rfc7009.html), [RFC 8252, native apps](https://www.rfc-editor.org/rfc/rfc8252.html) | standards; as the MCP text uses them | which program is meant; ending a connection from the app; any port at `localhost` (7.3) |
| [OpenID Provider Commands 1.0](https://openid.net/specs/openid-provider-commands-1_0.html) | draft 02 | later: delete everywhere |
| [NIST SP 800-63B-4](https://pages.nist.gov/800-63-4/sp800-63b.html) | final, 2025 | 15 characters alone, lists of common passwords, no expiry (3.1.1.2); 100 failures (3.2.2); no e-mail as second factor (3.1.3.2); recovery (4.2) |
| [RFC 8657, CAA for ACME accounts](https://www.rfc-editor.org/rfc/rfc8657.html), [Let's Encrypt on it](https://letsencrypt.org/docs/caa/) | standard | who may get a certificate for idp's name ([threat model](threat-model.md), T30) |
| [Google: checking an ID token](https://developers.google.com/identity/gsi/web/guides/verify-google-id-token) | | `sub` is the key; when Google may speak for an address |
| [Passkeys and related origins](https://passkeys.dev/docs/advanced/related-origins/) | 2026-12-08 | considered; not needed, passkeys stay on idp's page |

## Research

- A. Sudhodanan, A. Paverd: [Pre-hijacked accounts](https://www.usenix.org/conference/usenixsecurity22/presentation/sudhodanan), USENIX Security 2022.
- J. Cutler and others: [Cedar](https://arxiv.org/abs/2403.04651), 2024; [How We Built Cedar](https://arxiv.org/pdf/2407.01688), 2024.
- [Cedar on failing policies](https://docs.cedarpolicy.com/auth/authorization.html). Tried here with `cedar-wasm` 4.16.0 and
  `cedar-go` 1.9.5: a `forbid` that reads a missing attribute is skipped, the answer is "allow" with an error beside it. And with two ranges in
  `isInRange` the first denies and the second allows ([research](permissions-research.md#cedar-weighed-again)).
- Everything about rights in AWS, Google, Azure, Kubernetes and others, and about what people get wrong: [permissions-research](permissions-research.md).
- [authentik CVE-2026-47201](https://docs.goauthentik.io/security/cves/CVE-2026-47201/), [The Fragile Lock](https://portswigger.net/research/the-fragile-lock): why SAML comes last.

## Libraries, newest versions on 2026-12-24

Not chosen for good; each plan looks them up again (constitution, VI).

| Need | Rust | Go |
|---|---|---|
| Passkeys | `webauthn-rs` 0.6.3 (no OpenSSL any more) | only at idp |
| Signed tokens | `jsonwebtoken` 12.0.0 with `aws-lc-rs` | `go-jose` 4.1.9 or `lestrrat-go/jwx` 3.5.2 |
| OpenID client (Google, kit) | `openidconnect` 4.1.0; not taken for Google ([versions](versions.md)) | `coreos/go-oidc` 3.22.0 |
| TOTP | `totp-rs` 6.0.0 | |
| Comparing our rights with (tests only, [decided](permissions.md#decisions-that-are-jeans)) | `cedar-policy` 4.16.0 | `cedar-go` 1.9.5 |
| Passwords | `argon2` 0.6.0, `scrypt` 0.12.0 | `golang.org/x/crypto` |
| YAML, JSON Schema | `serde-saphyr` 3.1.0, `jsonschema` 0.67.0 | |
| Backup encryption | `age` 0.13.0 | |
| Certificate of the internal address | `rcgen` 0.14.12 | |
| SAML | `samael` 0.1.0, `bergshamra` 0.12.3, both young | |

We found no established Rust library for the whole provider side of OpenID Connect. `openidconnect` says itself that it is not a complete
provider, but has the types for discovery, key sets and ID tokens. So the endpoints are ours, the cryptography is not. They are held to the
[OpenID conformance suite](https://openid.net/certification/about-conformance-suite/), which runs locally in Docker.
