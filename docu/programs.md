# Programs

A program is anything people sign in to with idp: Gitea, Nextcloud, your own
service. It speaks OpenID Connect and is registered once per tenant. The code calls it
a client, as the standard does.

## One line, for programs with idp-kit

A program with `idp-kit` 0.3.0 or newer connects itself. *Administration → Programs → Add a program* gives one line; put it into
the program, on its page for administrators or as `<PREFIX>_IDP` before it starts. The page at idp waits, and goes on to *Who may use it* as soon as the program is there.

```mermaid
flowchart LR
    I[idp: make the line] -- "put it into the program" --> P[program makes its own key]
    P -- "says who it is, once" --> C[connected]
    C --> W[idp: who may use it?]
```

| | |
|---|---|
| The line | works once, for an hour if nothing else is chosen, and with an address only there. It is shown once; what nobody needs any more is withdrawn under *Open lines* |
| In a shell or a compose file | put it into single quotes: it contains `#` and `&` |
| By command, on the machine | `idp client pair --host id.example.org --name Notes` ([flags](configuration.md#commands)) |
| What it opens | nothing. Nobody may use the program until you say who. *Connect anew* hands on what the program may do [in others](#a-program-in-another-one); the page says what that is |
| "Not proved yet" | the program has said where it runs, and nobody has signed in there so far. The first sign-in proves it |
| Installed anew, key lost, or somebody else may have it | *Connect anew* on the program's page. Id, people and roles stay, everything it proved itself with before ends at once. Works for programs with a secret too |
| "No internal address yet" | programs connect at the [internal address](configuration.md#internal-address) only |

### Or it asks

With `idp-kit` 0.4.0 or newer a program can also ask, with a line that is the same for every program and no secret. It stands on the same page, under *Or it asks*. Whoever sets
the program up, a script or an agent too, never holds a key; you say yes.

```mermaid
flowchart LR
    L[the line for all] --> P[program asks,<br/>shows a code] -- "you type the code,<br/>or open its link" --> A[idp: which one is it?]
    A -- Connect --> W[who may use it?]
    A -- Refuse --> N[the program hears it<br/>and stops asking]
```

| | |
|---|---|
| Where the code stands | on the program's own page for administrators, and in its log. idp's lists show who asks, and never the code: it is how you know that it is *this* program |
| What to look at | the address, which stands largest. The name is only what the program calls itself |
| "At this address there is already …" | it was installed anew: *Connect anew* gives that one a new key. Or it is somebody else: *Refuse* |
| Nobody answers | it is over after 24 hours. At most 20 wait at a time, 3 from one network address |
| Refused by mistake | paste the line into the program again. It asks with a new code |
| Programs shall not ask | *Administration → Settings → Programs may ask to be connected* |

Why it is made like this: [pairing](pairing.md).

## By hand, for all others

Under *Administration → Programs → Add a program → By hand*: name, addresses and client id. The page then shows
what to enter in the program, with the secret, once. After that say who may use it:
groups, single people or everybody. Nobody may at first.

By command, on the machine:

```sh
idp client create --host id.example.org --id gitea --name Gitea \
  --redirect https://git.example.org/user/oauth2/idp/callback
idp client allow --host id.example.org --id gitea --email ada@example.org
```

The first command prints the program's secret, once. In the program enter:

| Asked for | Value |
|---|---|
| Discovery, issuer | `https://id.example.org`; some want `/.well-known/openid-configuration` behind it |
| Client id | what you gave as `--id` |
| Client secret | what the command printed |
| Scopes | `openid email profile`, and `groups` if it can use them |

| Flag of `client create` | Meaning |
|---|---|
| `--redirect A` | where the program gets its answers, several times if needed. Compared letter by letter, so copy it from the program. `https` only; `http` for `localhost` |
| `--after-logout A` | where people may go after signing out |
| `--backchannel-logout A` | where the program hears that somebody is signed out ([below](#hearing-of-a-sign-out)) |
| `--everybody` | everybody in the tenant may use it. Without it only those you `allow` |
| `--public` | it runs at its users' and can keep no secret: PKCE alone |
| `--key FILE` | it signs with a key of its own instead of a secret. The file holds the public key as a JWK, EC on P-256 or RSA from 2048 bits. Such a program must push its requests |
| `--rs256` | ID tokens with RS256, for software that does not know ES256 |
| `--no-pkce` | for old software without PKCE; only with a secret |

| Other commands | |
|---|---|
| `client allow`, `forbid` `--id I --email E` | who may use it; `forbid` ends their sessions there at once |
| `client new-secret --id I [--key FILE]` | another secret or key. The one before stays valid until the next change, so that nothing stops |
| `client remove --id I` | removes it with everything it got |

## What it learns

| Claim | With scope | |
|---|---|---|
| `sub` | always | the account, the same in every program, for ever. **Know people by this**, never by their address |
| `sid` | always | this sign-in, for signing out |
| `auth_time`, `acr`, `amr` | always | when and how the person proved who they are |
| `email`, `email_verified` | `email` | idp hands out confirmed addresses only. It is the primary one, or [the one somebody chose for this program](notifications.md#the-address-a-program-knows) |
| `name` | `profile` | |
| `locale` | `profile` | the language somebody chose in idp, such as `de` or `pt-BR`; left out if they did not say |
| `preferred_username` | `profile` | the username, if the person has one. Administrators give it, and nobody else ever gets the same |
| `groups` | `groups` | the names of the person's groups, but only of those that are assigned to this program. Of the others it learns nothing |

A renamed group reaches the program with the next sign-in, under its new name. Whoever
loses the last way into a program is signed out there at once. An ID token is valid for two
minutes: it says who has just signed in and is no key for later. An access token
opens `/oauth/userinfo` for ten minutes, nothing else. There are no refresh tokens. Something that is to work in a
person's place without them gets a [key](agents.md).

## Asking for more than a sign-in

| Parameter | The person |
|---|---|
| `max_age=900` | proves again that it is them if that was longer ago |
| `prompt=login` | proves it in any case |
| `prompt=create` | sees *Open an account* instead of *Sign in*; whoever is signed in goes straight back. Not together with others |
| `acr_values=2` | needs a code or a passkey |
| `acr_values=phr` | needs a passkey |

| `acr` | Reached with | `amr` |
|---|---|---|
| `1` | the password | `pwd` |
| `2` | also a code from the app, or a recovery code | `pwd`, `otp` |
| `phr` | a passkey, with finger, face or PIN | `swk`, `user` |

- What is stronger will do as well.
- idp asks once. Whoever has no passkey comes back with what they have, so **the program
  checks `acr` and `auth_time` itself** and says what is missing.
- Whoever proves it again in a browser that is signed in needs no password with the code;
  `amr` is then only `otp`.

## What the person sees

```mermaid
flowchart TD
    P[program sends the browser] --> K{program and<br/>address known?}
    K -- no --> X[page: what is wrong.<br/>Nobody gets an answer]
    K -- yes --> S{signed in?}
    S -- no, or the program<br/>wants it again --> F[sign-in page] --> A
    S -- yes --> A{may they use it?}
    A -- yes --> C[back with a code]
    A -- no --> D[page: not for this account] --> B[back with access_denied,<br/>or another account]
```

A request that waits for a person lies on the server for 15 minutes. The first browser
that opens it has it for itself, and it yields one code.

## Signing out

A program sends people to `/oauth/logout`. If it shows the ID token of this very session, idp
signs them out and sends them back. Otherwise idp asks first, because anybody can write such
a link.

### Hearing of a sign-out

A program keeps a session of its own, so somebody who is suspended here is still signed in
there. If it has an address for it (*back-channel logout URI*), idp calls it:

```mermaid
flowchart LR
    E[the sign-in there ends] -- same transaction --> O[(logouts)]
    O -- at once --> P[program]
    P -- does not take it --> W[1 s, 5 s, 1, 2, 4 … 60 min,<br/>for about a day] --> P
```

| It ends when | |
|---|---|
| the person | signs out here, ends a browser or this program under *Account*, changes the password, leaves |
| an administrator | suspends or removes them, takes the last way in, removes the program |
| the time | 30 days after signing in there, or when the browser's sign-in at idp is over |
| something is wrong | a code was used twice |

- What the program gets: `POST` with `logout_token`, a JWT of the type `logout+jwt` for two minutes,
  with `sub` and `sid`, signed like its ID tokens. The program checks it and ends the session with this
  `sid`. Each try has a new token.
- It has taken it if it answers with 2xx within five seconds. Redirects are not followed. After a day idp
  gives up and writes that into the audit log.
- If the address changes, what still waits goes to the new one. Without an address nobody is told.
- The address must begin with `https://`. If its certificate is from a CA of your own:
  `SSL_CERT_FILE` ([configuration](configuration.md)).

**Whoever writes a program** also does this if they can: a program without such an address is a place where
a suspended person goes on working until its own session is over.

## Roles given at idp

A program can leave to idp who may do what in it ([permissions](permissions.md)). It brings a list of what can be done there, the **manifest**; at idp an
administrator gives the roles in it to people and groups. A program without one stays as it is: whoever is let in may use it.

```mermaid
flowchart LR
    M[manifest in the<br/>program's repository] -- "at every start" --> I[idp]
    A[administrator<br/>gives roles] --> I
    I -- "who may do what, within a second or two" --> C[(copy in the program)]
    C --> Q{check}
```

1. **Write down what can be done.** One action for each thing that somebody may do and somebody else may not, each with its level. [Example](../specs/004-permissions/contracts/example.manifest.yaml),
   [all fields](permissions.md#the-manifest), [schema for the editor](../specs/004-permissions/contracts/manifest.schema.json).

   | Level | The wrong person did it once |
   |---|---|
   | `read` | they saw something |
   | `change` | something is different, nothing is in danger |
   | `manage` | others have rights now, secrets or money are gone, or everything can be broken |

2. **Ask for the action, never for the role:** "may Bob do `page.edit`", not "is Bob an editor". Roles change at idp, the code does not.
3. **Keep the program's own rules.** "Only one's own notes" stays in the program. Both have to say yes.
4. **Send it at every start and keep a copy.** `idp-kit` does it, for Rust and Go: it sends the manifest, waits for news, keeps the copy beside the program's data and
   answers from it. Without the kit: [two calls](../specs/004-permissions/contracts/http.md) at the internal address.
5. **Compare first.** With `compare` the program goes by its own roles and logs where idp would answer differently. When a week says nothing any more, switch to `idp`.
6. **Say where somebody is, and how they signed in.** An administrator can make [rules](permissions.md#rules): "nobody manages anything, unless from home or with a passkey". The program needs three facts for
   that, and passes them with every question: the address of the person, the time of their sign-in (`auth_time`) and its strength (`acr`). What it does not pass counts as not met. **Behind a proxy it must read the
   address that the proxy hands on**, and only from its own proxy; then an administrator says on its page that it knows where people are.
7. **"Needs" is not "no".** When the kit answers that a fresh or stronger sign-in would do, send the browser to idp for it (`max_age`, `acr_values`) and back to the same place. `prove` in the kit does it, and takes
   nobody else than who left.

| What happens | |
|---|---|
| The program has a new version | raise `version` with every change of the file. If nobody gets more by it, it counts at once; otherwise the old one goes on until an administrator says yes. The program runs either way |
| The manifest has a mistake | all of them stand in the program's log and on its page at idp; the version before goes on |
| An older version of the program runs again | nothing changes. Actions that the new one has no more work for 90 days |
| idp does not answer | the copy goes on: 15 minutes for what manages, 24 hours for the rest. Then the answer is no |
| A rule holds nowhere, or a network does not count | *Administration → Rules* says for each program why |
| Somebody may not do something | *Administration → Why not?* goes through it step by step |

## A program in another one

One program can use another one by itself, with a role that an administrator gives to it, and without any secret in its settings
([how it works](permissions.md#programs-in-the-copy)). Both need `idp-kit` 1.2.0 or newer.

| Who | Does |
|---|---|
| the one that is called | has [roles at idp](#roles-given-at-idp), **says in its code which of its data a program reaches**, and then switches on that it lets programs in |
| the one that calls | is connected [with a line](#one-line-for-programs-with-idp-kit), knows address and id of the other one, and asks the kit for a new proof for each call |
| an administrator | *Give a role* on the page of the one that is called, with the program under *Who* |

How both sides look in the code: [guide of idp-kit](https://github.com/avrilogic/idp-kit/blob/master/docu/use.md#another-program-that-comes-for-itself).

| It says | |
|---|---|
| "Connects with a password. *Connect anew* …" | the program has no key of its own. The line from *Connect anew* on its page gives it one; people and roles stay |
| "… does not let any in yet" | the one that is called has an older kit, or has not switched it on, or has not asked idp since |
| 401 from the other one | wrong id or issuer in the settings of the one that calls, clocks more than a minute apart, a proof used twice, or no role there |
| 403 | the role does not contain it, or a rule stands in the way: *Why not?* answers that for programs, too |
| Before it had a key of a person | let both work beside each other for a few days, then end the key |

## Settings on the page of idp

People can set what a program tells them, and how, in idp beside everything else ([how it looks](notifications.md#in-your-programs)). The program keeps its
own page, its own rules and the settings themselves. It needs `idp-kit` 1.3.0 or newer (`channel`), which keeps a two-way stream open to idp.

| The program | |
|---|---|
| fetches a token | `client_credentials` with `scope=channel`, and only that scope. The kit does it, and opens the next channel before the token ends |
| says who it is asked about | an account by its `sub`; the program looks it up as it does for events |
| answers with its kinds | in its own words, in the language of the question if it speaks it: name, a sentence, a heading, and which ways there are to choose from |
| refuses | in its own words, for example what guards an account. idp shows them |
| never needs | an address that idp could reach, or a second place for the settings |

One that has no kit, or an older one, stands on the page with the remark that its settings are on its own pages.
How to write it: [guide of idp-kit](https://github.com/avrilogic/idp-kit/blob/master/docu/use.md), and [the contract](../specs/017-settings-of-programs/contracts/channel.md).

## Gone for good

30 days after somebody was removed, idp deletes the account and tells every program where they have been. A program with idp-kit 1.5 can clear up by itself then:
[what it has to do](https://github.com/avrilogic/idp-kit/blob/master/docu/use.md#gone-for-good). idp keeps nothing of the person but the id.

*Administration → Overview* says under *Worth a look* where something may be left, and the page of the program since when:

| The program | Shown | Over when |
|---|---|---|
| names all its accounts when it compares (`accounts` in the kit) | after a day | it does not name the account any more |
| hears of it, and does not name all | at once | somebody has looked there and ticks it off |
| asks idp for nothing: finished software, or an app behind an outpost | at once | the same |

idp has no name to show any more, only the id. It is what the program knows as `sub`; finished software usually shows it beside the account, as the id at the provider.

**An old backup in a program** brings back whoever was deleted since. idp says once more that they are gone, and the program clears up once more. A program that does not name all its accounts hears it as
well, but there you have to look yourself: nobody is told that it is open again.

## If something does not work

| | Reason |
|---|---|
| "Wrong address" | the redirect address differs from the registered one, often by a `/` at the end |
| "This sign-in is over" | more than 15 minutes, a second browser, or "back" after signing in |
| `invalid_client` | wrong secret, or the program proves itself in another way than registered |
| `invalid_grant` | the code is older than 60 s, was used before, or the address or verifier differs. A code used twice also ends the session of the first use |
| `404` from `/permissions/…` | the program asks at the public address; these two are at the internal one |
| "no manifest is accepted yet" | the first manifest waits for an administrator: the program's page at idp says so |
| "code_challenge is missing" | the program knows no PKCE: turn it on there, or `--no-pkce` |
| A program does not connect with its line | its log says why. `other_host`: the line is for another address. `invalid_token`: used, withdrawn or too old, make another one. Without a key in the line: programs may not ask here |
| A program asks and shows no code | too many wait: refuse those that nobody needs, under *Programs* |

The endpoints one by one: [contracts/http.md](../specs/001-accounts-and-oidc/contracts/http.md).

## Tried with

| Program | When | |
|---|---|---|
| `openid-client` 6 | every test run | `webui/tests/api/program.ts` |
| Programs with [idp-kit](https://code.jeanavril.com/jean/idp-kit), in Rust and Go | every day | those of the author: signing in, the second channel, [roles given at idp](#roles-given-at-idp) |
| Suite of the OpenID Foundation, 5.3.6 | 2026-12-24 | no failure: [conformance](conformance.md) |
