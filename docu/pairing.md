# Pairing: a program connects itself

Draft of 2026-12-26 for an idea of Jean, the author: plug and play, a USB port for programs. [Decided](#decisions-that-are-jeans) on the same day. **Built: [with a pairing key](#with-a-pairing-key-b-c) and
[asking](#asking-a-d)**, how to use both stands in [programs](programs.md#one-line-for-programs-with-idp-kit).
[Spec](../specs/012-pairing/spec.md), [plan](../specs/012-pairing/plan.md), [what goes over the wire](../specs/012-pairing/contracts/http.md).

By hand, an administrator carries address, client id and secret into a program, for roles also idp's internal address and the certificate
of its CA ([programs](programs.md)). The aim: one line, one yes, one minute.

## In short

- The program makes its own key pair. **No secret that lasts is ever carried by anybody.**
- What is carried is **one line**: where idp is, how to recognise it, and, if wanted, a pairing key that works once.
- There is **one endpoint** for all ways. With a pairing key the program is connected at once; without one it waits for an administrator.
- **Connected opens nothing.** Nobody gets in before an administrator lets them in. One exception since 2026-12-28: *Connect anew* for a program that has [roles in others](permissions.md#programs-in-the-copy) hands these
  on, and the page names them before the line is made ([S4](../specs/016-service-identity/spec.md#decisions-that-are-jeans)).
- Finished software that only knows OpenID Connect stays as it is: added by hand, with a secret.

```text
https://id.example.org/#at=idp.internal:8861&ca=<fingerprint of idp's CA>                    the same for every program, not secret
https://id.example.org/#at=idp.internal:8861&ca=<fingerprint of idp's CA>&key=idpp_<secret>        with a pairing key
```

What stands behind `#` is not sent anywhere if somebody opens the line in a browser by mistake.

## The ways compared

| | A: the program asks | B: pairing key, pasted | C: pairing key, by environment | D: by a script |
|---|---|---|---|---|
| Carried | the public line; back: a code of 8 letters | the line with a key | the same, as `<PREFIX>_IDP` or `_FILE` | the public line |
| Secret on the way | **none** | for an hour, once | for an hour, once | none |
| How idp knows the program | the code that only this program shows | it holds the key made a minute ago | the same | as A |
| Person needed | touch when approving | touch when making the key | the same | touch when approving |
| Weak spot | an administrator who approves the wrong one | the line ends up in a log or a chat | the same, more likely | as A |
| Good for | what agents and scripts deploy | a program with a page | containers | many projects |

A and D are the same thing, and so are B and C. So there are two modes, *with a key* and *asking*, and one endpoint.

**Recommendation:** build *with a key* first: it proves the most, and asks for the least judgement. *Asking* right after it: for programs that an agent deploys it is the better
one, because the agent never sees a secret.

## With a pairing key (B, C)

```mermaid
sequenceDiagram
    participant A as Administrator
    participant I as idp
    participant P as Program (idp-kit)
    A->>I: New pairing key (touch)
    I-->>A: the line, shown once
    A->>P: paste it, or set it as environment variable
    P->>P: make a key pair and save it, before anything is sent
    P->>I: internal address: which CA is this?
    P->>P: fingerprint as in the line? If not: stop, nothing was said
    P->>I: pairing key, public key, name, addresses
    I->>I: one transaction: program added, key used up, log
    I-->>P: client id
    P->>I: manifest, as at every start
    Note over A,I: the page changes: "Field Notes is connected.<br/>Nobody may use it yet. Who may?"
    A->>I: Family, as Editor
```

If the answer is lost, the program asks again with the same key pair and gets the same answer. "Once" means: for one public key.

## Asking (A, D)

```mermaid
sequenceDiagram
    participant A as Administrator
    participant P as Program (idp-kit)
    participant I as idp
    P->>I: internal address, CA checked:<br/>public key, name, addresses
    I-->>P: waiting. Code WDJB-MJHT, link
    P-->>A: shows code and link on its page and in its log
    A->>I: opens the link, or types the code
    I-->>A: "Field Notes" says it is at https://notes.example.org,<br/>asked from 192.168.1.20, 2 min ago
    A->>I: Connect (touch)
    P->>I: the same question again
    I-->>P: client id
    P->>I: manifest, as at every start
```

- **The code cannot be skipped.** The list shows that somebody asks; only the code says who. This is the pattern of the device grant (RFC 8628), whose known weakness is
  an administrator who is sent somebody else's code. RFC 10027 advises to avoid it for anything sensitive, or to add trusted networks and little scope. Hence: at the internal address only, and
  what is approved opens nothing.
- At most 20 wait at a time, 3 from one network address, for 24 hours each.
- Whoever was refused is not asked about again, until a person in the program begins anew.
- The code belongs to what was read. If the program says something else about itself, it gets another code, and the one of before finds nobody.
- An address that belongs to a program already gets no second one: only *Connect anew*, or no.

## What the program tells

As in dynamic client registration (RFC 7591), with one field of ours. A closed list; everything else is ignored and shown nowhere. What can be done in the program follows a moment later: the
[manifest](permissions.md#the-manifest), unchanged, on the way it takes today. So connecting and choosing roles are two steps on one page, and a stranger can send idp 8 kB and not 256.

| Told | Field | What idp does with it |
|---|---|---|
| name | `client_name`, may be missing: then the name of the software | shown as "says it is"; the administrator can change it, and a name given with the pairing key wins |
| addresses | `redirect_uris`, `post_logout_redirect_uris`, `backchannel_logout_uri` | all of one origin, else refused. Shown larger than the name: this is where people will be sent |
| public key | `jwks`, by value only | never fetched from an address |
| whose data can be kept where | `idp_accounts`: `link` (an account here can be connected), `keep` (idp can keep it), `change_here` (name and password can be changed in the program) | shown. **What it can do is not what it may:** `change_here` stays off until an administrator allows it ([D3](design.md#decisions-that-are-jeans)); `keep` and `change_here` need 002 and 003 |

The request proves that the sender holds the private key, with a DPoP proof (RFC 9449). Afterwards the program proves itself with `private_key_jwt`, which idp knows already.
DPoP for access tokens is not needed: they reach idp's own API only.

## What a pairing key may do

| | |
|---|---|
| Does | adds **one** program with one public key, or gives a new key to **one** program that was named when it was made |
| Does not | read anything, change another program, let anybody in, give a role |
| How often | once. There are no reusable ones |
| How long | 1 hour; 15 minutes, a day or a week can be chosen |
| Who makes it | an administrator, with a touch. Or the command `idp client pair` on idp's machine |
| Kept as | hash, like every secret that need not be read again |
| Can be bound to | a name and the host at which the program runs. Another host is then refused |

## Who is who

**How does the administrator know that it is this program?** With a key: they carried it there themselves. Asking: by the code on the program's own page or in its log. Name, version and
software are told by the program and prove nothing (RFC 7591, section 5, says the same). The last proof is the first sign-in: only whoever answers at the address *and* holds the key can
finish one. Until then the page says "address not proved yet".

**How does the program know that it is idp?** By the fingerprint of idp's own CA in the line. The program fetches the certificate, compares, and says nothing if it differs. kubeadm and step-ca do
it the same way. So neither the edge machine nor a changed DNS entry can pose as idp ([T30](threat-model.md#running-it)). A line without a fingerprint is refused.

## Afterwards

| What happens | Result |
|---|---|
| Restart, new image, move with its database | nothing: the stored key counts. The variable can be removed; only a pairing key in it that was not used yet is taken |
| The variables are copied to a second installation | the key is used up. The second one runs without idp and says so |
| The database is copied as well (test system) | it notices that it runs at another address than registered, and does not act as the original. Signing in there fails, since the address is not registered |
| Installed anew, database empty | *Connect anew* on the program's page gives a line for **this** program. Id, people and roles stay, those in other programs too, and the old key ends at once, there as well |
| Private key stolen, or somebody fears so | the same |
| Somebody asks with the address of a program that exists | idp says so and offers *Connect anew* or refusing, never by itself |
| New address of the program | an administrator changes it at idp, with a touch, as today. Until then the program takes itself for a copy and says what is missing |
| Removed at idp | the key is dead. The program says so and does **not** ask again by itself |
| Pairing key too old at the first start | the program starts without idp and says what to do |
| idp restored from a backup | open pairing keys and waiting programs end. A program added since is unknown and has to be connected anew |

A key that nobody has seen does not wear out, so there is no exchange by the calendar.

## Finished software

| | |
|---|---|
| Software that only knows OpenID Connect | as today: by hand or `idp client create`, with id and secret. Nothing changes for what runs |
| Own programs with a secret | go on. *Connect anew* turns the secret into a key when somebody works on them anyway |
| Faster by hand | *later*: recipes, "Gitea at this address", which fill in the redirect address and show the four values under the names the software uses |
| Software without any login | an [outpost](outposts.md). It joins with a line like this one |

## What others do

| | Taken | Not taken |
|---|---|---|
| [RFC 7591](https://www.rfc-editor.org/rfc/rfc7591.html), registration | the request; the initial access token is our pairing key | software statements: signed by a publisher, and we have one publisher |
| [RFC 7592](https://www.rfc-editor.org/rfc/rfc7592.html), managing it | | the registration access token: a second lasting secret |
| [RFC 8628](https://www.rfc-editor.org/rfc/rfc8628.html), device grant; [RFC 10027](https://www.rfc-editor.org/rfc/rfc10027.txt) (August 2026) on its attacks | code, its letters, asking again; trusted network, little scope | |
| [Client ID metadata documents](https://datatracker.ietf.org/doc/draft-ietf-oauth-client-id-metadata-document/) (draft 03, November 2026) | | idp would have to fetch addresses that strangers name, and must not fetch from private networks, where our programs are. Right for MCP clients ([006](../specs/006-machines-and-agents/spec.md)), whose specification prefers it to registration |
| [OpenID Federation 1.0](https://openid.net/specs/openid-federation-1_0.html) (final, February 2026) | | for many parties with a common anchor; here there is one |
| [SCIM](https://www.rfc-editor.org/rfc/rfc7644.html) | | idp would push accounts into programs. Here the program fetches, and an account appears with the first sign-in |
| [Tailscale](https://tailscale.com/docs/features/access-control/auth-keys) | one-off keys, approval apart from joining | reusable keys: their own page calls them very dangerous if stolen |
| [Kubernetes](https://kubernetes.io/docs/reference/setup-tools/kubeadm/kubeadm-join/) | short token with the CA's fingerprint in one line; the node makes its own key | approving by itself what then has rights |
| [ACME](https://www.rfc-editor.org/rfc/rfc8555.html#section-7.3.4) account binding | the idea that a carried key only vouches for the own one | its MAC: the fingerprint already keeps the key from strangers |
| [Matter](https://developers.home.google.com/matter/primer/commissioning) | code at the device, then keys of its own | certificates of makers |
| [Cloudflare Tunnel](https://developers.cloudflare.com/tunnel/advanced/tunnel-tokens/) | | whoever has the token *is* the tunnel, for good. This is what we avoid |
| [Home Assistant](https://developers.home-assistant.io/docs/core/integration/config_flow) | what is found is never added without a person | |
| [GitHub App manifest](https://docs.github.com/en/apps/sharing-github-apps/registering-a-github-app-from-a-manifest) | the app describes itself, a person confirms and may rename it | the private key is made there and sent |

**Keycloak shows where this goes wrong.** Five advisories of 2026 about its registration, and the rule for us from each:

| | What happened | Rule |
|---|---|---|
| [CVE-2026-1180](https://access.redhat.com/security/cve/CVE-2026-1180) | a program named an address for its keys, and the server fetched it from the inside | idp fetches nothing that a registration names |
| [CVE-2026-9705](https://access.redhat.com/security/cve/CVE-2026-9705) | an old registration token switched a disabled program on again | nothing from pairing outlives it |
| [CVE-2026-16102](https://access.redhat.com/security/cve/CVE-2026-16102), [CVE-2026-96547](https://access.redhat.com/security/cve/CVE-2026-96547) | a program decided which claims it gets, and made itself administrator | a registration says nothing about claims |
| [CVE-2026-105306](https://access.redhat.com/security/cve/CVE-2026-105306) | dangerous settings were not filtered | a closed list, not a list of what is forbidden |

## Threats

They stand in the [threat model](threat-model.md#services-outposts-tenants): **T45** stolen pairing key, **T46** false idp, **T47** false program, **T48** a registration that makes idp do something, **T49** what was
removed comes back, **T50** a copy that acts as the original. Touched as well: T6, T7, T17, T26, T28, T30, T32, T36.

What is left when all of it is built: an administrator who approves the wrong program without reading **and** then lets people in gives their names and addresses away. Nothing earlier in the chain opens anything.

## Decisions that are Jean's

All seven decided on 2026-12-26, as recommended.

| # | Question | Decision | Hard to change later? |
|---|---|---|---|
| K1 | One line for everything, instead of address and key in two fields? | **yes.** It also brings the fingerprint, which nobody would copy by hand | **yes**: it stands in every program |
| K2 | Pairing keys: once, one hour, never reusable? | **yes** | no |
| K3 | With a key connected at once, without a second yes? | **yes.** Making the key was the yes, and it opens nothing | no |
| K4 | May programs ask without a key? | **yes**, at the internal address only, with code and touch, and it can be switched off | no |
| K5 | May a script connect a program with nobody there? | **no**, except by the command on idp's machine. Otherwise the program asks and a person says yes. It keeps "no rights by a key" (T32) | no |
| K6 | When? | **before 002**: the kit learns its own key and the internal address here, and 002 needs both. First program: a new one from the template | no |
| K7 | Recipes for finished software? | **later**, with the next one that is connected | no |

Taken with them: the certificate of idp's own CA has an endpoint of its own beside the contract, at the internal address (constitution, III, version 1.2.1). What hangs on each decision,
should one be changed: [plan](../specs/012-pairing/plan.md#if-a-decision-is-changed).

## Not verified

- That a Matter device opens for pairing for 15 minutes and stops after 20 wrong codes stands in secondary sources only; nothing here rests on it.
- No finished software was found that registers itself at a provider and waits for a yes; the search was short.
