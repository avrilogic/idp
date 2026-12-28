<p align="center">
  <img src="webui/static/favicon.svg" alt="" width="72" height="72">
</p>

<h1 align="center">idp</h1>

<p align="center">
  One account for everything you host yourself, and one place that says who may do what.<br>
  A self-hosted identity provider for a household, a club or a small team: one container and PostgreSQL.
</p>

<p align="center">
  <img src="docu/images/overview.webp" alt="The overview of the administration: a map with a line for each group and a stop at every program it may use." width="820">
</p>

## Why

Whoever hosts more than two programs has more than two lists of accounts. Everybody has a password for each of them, and when somebody leaves,
nobody knows where they can still get in. idp keeps the accounts in one place, and it goes on where most sign-in servers stop:

- **Out means out, in about a second.** With OpenID Connect alone, whoever is signed in to a program stays in, whatever happens at the
  server. Programs with [idp-kit](https://code.jeanavril.com/jean/idp-kit) stay in touch with idp: suspend somebody, and they are out everywhere.
- **Rights in one place, with an answer to "why not?".** A program says what can be done in it. You give roles and make rules, see what a
  change does before you make it, and ask why somebody can do something, or cannot.
- **A program connects with one line.** You paste it into the program, which makes its own key. Nobody carries a secret around.
- **Agents and scripts have a place of their own.** A key can do less than its owner and ends with them. Apps that speak MCP connect
  themselves, and you choose what they may do.
- **Made to be understood.** Every page says in plain words what happens. There are four looks, and people choose theirs.

```mermaid
flowchart LR
    P[People<br/>password, passkey, Google] --> I[idp]
    I -- OpenID Connect --> S[Software you install,<br/>such as Gitea]
    I -- "idp-kit: sign-in, rights,<br/>and word at once when they end" --> O[Programs you write]
    I -- outpost --> W[Pages without<br/>a sign-in of their own]
    A[Agents and scripts] -- a key that can do<br/>less than its owner --> O
```

## Screenshots

| | |
|---|---|
| ![Signing in: a pass on the left shows where it goes on to](docu/images/signin.webp) | ![The account page: a map of the browsers and programs in which one is signed in](docu/images/account.webp) |
| **Signing in** shows where it goes on to. | **Your account:** where you are signed in, as a map. Press a stop to sign out there. |
| ![Giving a role: on the right stands what changes, for whom](docu/images/give.webp) | ![Why not: the steps by which a program decides](docu/images/why.webp) |
| **Giving a role** says first what changes, and for whom. | **Why not?** The steps by which a program decides. |
| ![An app asks to work in somebody's place](docu/images/agent.webp) | ![The overview in dark mode](docu/images/overview-dark.webp) |
| **An agent** gets what you choose, and for how long. | **Dark**, like the system or as you choose. |

All pages: [user guide](docu/user-guide.md).

## What it does

| | |
|---|---|
| **Accounts** | passwords of at least 15 characters, but not the ones everybody takes, passkeys, codes of an app, recovery codes, Google; invitations and a way back by mail |
| **[Programs](docu/programs.md)** | OpenID Connect provider: code flow with PKCE, back-channel logout, pushed requests, `private_key_jwt`; passes the basic tests of the OpenID Foundation's suite |
| **[Confirmed sign-in](docu/confirmed-sign-in.md)** | for programs with idp-kit: a sign-in counts once both sides have confirmed it over a second channel |
| **[Rights](docu/permissions.md)** | roles, groups and rules for all programs; each program decides by itself from its own copy of the list, for up to a day also while idp is away |
| **[Accounts that exist already](docu/services.md)** | move from a program to idp with their password, and back |
| **[Agents and scripts](docu/agents.md)** | keys, and OAuth for MCP |
| **[Outposts](docu/outposts.md)** | put the sign-in in front of pages that have none, beside nginx, Traefik or Caddy |
| **[Two instances](docu/instances.md)** | the second one takes the place of the first, by command or by itself |
| **[Backups](docu/operations.md#backup-and-restore)** | encrypted, every night and every minute, with a restore that was tried |

What it is not: a server for large companies. There is no SAML, no LDAP and no SCIM, and administrators can administer everything. If you need
that, look at Keycloak, authentik or Zitadel.

## Try it

On your own computer, with a mailbox that catches every mail: [docu/try.md](docu/try.md). In short:

```sh
git clone https://code.jeanavril.com/jean/idp.git && cd idp
docker compose -f deploy/try.yml up -d --build --wait idp mail
docker compose -f deploy/try.yml exec idp /idp tenant create --host localhost:8860 --name "At home"
docker compose -f deploy/try.yml exec idp /idp account create --host localhost:8860 --email ada@example.org --name "Ada Example" --admin
```

Then open <http://localhost:8860>.

## Run your own

One Linux machine with Docker, a name, a mail server and a reverse proxy with TLS: [deployment](docu/deployment.md) goes through it step by
step, with fetching the backups, restoring and a second machine. All settings are in [configuration](docu/configuration.md), and what to do
when something is wrong in [operations](docu/operations.md).

There is no ready image. You build it from this repository, and so you know what is in it:

```sh
docker build -t idp:1.1.0 --build-arg VERSION=1.1.0 .
```

Version numbers follow [Semantic Versioning](docu/releases.md); what changed is in the [changelog](CHANGELOG.md).

## How safe is it

Read this before you trust it. idp is young: in daily use since 24 December 2026, made by one person with the help of AI, and nobody from outside has examined it
so far. What was done instead is written down, so that you can judge it: a [threat model](docu/threat-model.md) in which every
threat has an answer, what remains, and the tests that hold the answer; a [review](docu/review.md) by AI agents that were told to break it, with what they found; the
[conformance tests](docu/conformance.md); and the [sources](docu/sources.md) behind the decisions. Found something? [SECURITY.md](SECURITY.md).

## Inside

| Part | What |
|---|---|
| `proto/` | the contract: Connect services, source of all generated code |
| `backend/` | Rust: the service, the outpost and the witness, one program with the web app built in |
| `webui/` | SvelteKit 3 and Svelte 5 |
| `docu/` | [user guide](docu/user-guide.md), [design](docu/design.md), [architecture](docu/architecture.md), [development](docu/development.md), [deployment](docu/deployment.md), [configuration](docu/configuration.md), [operations](docu/operations.md), [programs](docu/programs.md), [mail](docu/mail.md), [updates](docu/updates.md), [versions](docu/versions.md) |
| `specs/` | [how each part was designed](specs/README.md), written with Spec Kit |

Programs in Rust and Go connect with [idp-kit](https://code.jeanavril.com/jean/idp-kit).

To work on it: `docker compose up -d db mail`, then [docu/development.md](docu/development.md).

## License

[AGPL-3.0](LICENSE). You may run, change and share idp; if you offer a changed version as a service to others, share your changes with its
users. idp-kit is under the MIT license, so the programs that you connect stay yours. What is copied from others is named in [THIRD-PARTY.md](THIRD-PARTY.md).
