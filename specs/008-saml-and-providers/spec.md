# Feature Specification: SAML and more providers

**Created**: 2026-12-24 · **Status**: on demand · **Needs**: 001

Not built until a concrete app needs it. Everything known here speaks OpenID Connect or stands behind an outpost.

## When SAML is needed

| | Requirement |
|---|---|
| FR-701 | Provider side only: sign-in started by the app (redirect or POST binding), metadata, signed assertion **and** signed answer |
| FR-702 | The answer goes only to an address registered beforehand; an address in the request must equal it |
| FR-703 | Requests are read with a strict parser: no DTD, no external entities, 64 KB, one parser for checking and reading. A signature on a request is checked over exactly what is then used |
| FR-704 | Subject per app, stable, not the e-mail address unless the app insists |
| FR-705 | Off by default, a build feature, so that nobody carries the XML code who does not use it |
| FR-706 | No single logout by SAML; the session at the app ends by its own time |

**Accepted when** the app that caused it signs in, and known attacks on the parser (signature wrapping, comments in names, two assertions)
are refused.

## More providers

Every provider that speaks OpenID Connect is a form in the admin area since phase 1. GitHub (OAuth without OpenID Connect) and Apple need an adapter each: the
subject is their numeric id or `sub`, never a name or address. One is built when somebody asks for it.
