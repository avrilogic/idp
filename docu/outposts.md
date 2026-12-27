# Outposts and copies

"Outpost" hides three wishes. They need different things:

| Wish | Answer |
|---|---|
| W1 Protect apps that have no login of their own | an **outpost**: forward auth beside the reverse proxy |
| W2 Services go on when idp is away, answers are fast | each service (and outpost) holds its own **read copy**, by `idp-kit` |
| W3 Signing in works even when idp's machine is broken | a **second instance** that takes the place of the first: [instances](instances.md) |

## The options compared

| | A: copies in the services, one writer | B: outposts as read replicas for others | C: a second instance that takes over | D: signed ledger per user, several writers |
|---|---|---|---|---|
| What it is | what idp-kit does anyway | an extra server that answers for services nearby | a complete idp on a second machine, kept up to date by PostgreSQL | every change is a signed, chained entry; any node may add and check |
| Works while idp is away | sessions, permissions | the same | **everything**, as soon as it has taken over | everything, everywhere |
| Data may be old | 2 s; limit 24 h / 15 min | the same plus one hop | no: a change counts when both have it | unknown: a chain proves order and origin, **not that nothing newer exists** |
| Revocation while cut off | takes effect at the limit | the same | not applicable | **not solved**; needs the same time limits on top |
| Secrets at the edge | none of idp's | names, session hashes | everything, so it stands where idp itself could stand | password hashes and seeds on every node that shall sign people in |
| Two changes at once | cannot happen | cannot happen | cannot happen | forks, need rules, and such rules fill pages |
| Deleting a person | delete | delete | delete | contradicts an append-only chain; needs key shredding |
| Code | in the kit already | a server role, its protocol, its cache rules | little: who may write. The copying is PostgreSQL's | the largest part of the project |

**Recommendation: A for everybody, C for the case that idp's machine dies, and an
outpost only for W1.** An outpost is then nothing special: a service like any
other, that happens to guard others. B is not built: our services are few and
each already holds what it needs.

### Why not a ledger per user

Jean, the author, asked again on 2026-12-25, for two instances that both work, without the cryptography: versions, and the later one wins. That is another question and has
a page of its own, with the comparison made anew: [instances](instances.md). This section is about the chain only.

The idea is attractive, because it sounds as if every place could then decide
alone. But the question at the edge is always "is this **still** valid?", and no
signature can answer it. A cut-off node sees a perfect chain that ends before the
revocation. So D needs the same freshness limits as A and pays for the rest
in addition: merging, forks, key change over old entries, secrets everywhere.
It would pay off if several writers did not trust each other. Here there is one owner.

Two of its ideas are worth having and are in the design: a number that only goes up,
so that nobody can be served an old state (`epoch`, `version` in the
[bundle](permissions.md#where-it-is-decided)), and chained seals over the
[audit log](accounts.md#audit-log).

## The outpost (W1)

`idp outpost`: the same binary in another role, beside the reverse proxy that ends
TLS for the app. It is a program like any other, made with [`idp-kit`](programs.md), and has no database. What goes over the wire, letter by letter:
[contract](../specs/005-outposts/contracts/http.md).

```mermaid
sequenceDiagram
    participant B as Browser
    participant N as Reverse proxy
    participant O as Outpost, same machine
    participant I as idp
    participant A as App
    B->>N: GET app.example/page
    N->>N: remove identity headers the client sent
    N->>O: auth request: address, method, cookie
    alt path is free, or the session goes on and they may use the app
        O-->>N: 200 + headers for the app
        N->>A: request + X-Idp-User, X-Idp-Groups, X-Idp-Assertion
    else nobody is signed in
        O-->>N: 401 or 302 + where to sign in
        N-->>B: redirect to app.example/.idp/start
        Note over B,I: the confirmed sign-in, as in any service,<br/>back to app.example/.idp/callback.<br/>Whoever may not use the app is told so by idp
    else idp was not heard of for too long
        O-->>N: 503
    end
```

- **Every protected host is a client of its own**: its own redirect address, its own
  `__Host-` cookie, its own audience. A cookie stolen from one app opens no other. So each has a name of its own: browsers keep one set of cookies for all ports of a name,
  and a second host that differs in the port alone is refused. idp makes the client when an administrator lets an outpost guard a
  host, and removes it with the host. Who may use it is said on the page of the program.
- **What it knows:** for its hosts only: who has been there and may use them, with names and groups that go
  into headers, hashes of its session cookies, its own key. All in one file, which is replaced as a whole.
- **What it may decide alone:** yes and no for a session it has seen confirmed, while
  its copy is fresh enough; ending a session. **Not:** signing in, changing anything,
  extending anything. While idp is away nobody new gets in, and whoever is signed in stays for a day, or for 15 minutes where the host is marked so. The same if idp
  still says who is signed in, but not any more who may use the host.
- **What it may ask:** which hosts it guards and who may use them, and for each of these hosts what any program may ask. With the same key it is nobody
  else (FR-408).
- **Headers:** `X-Idp-Id` (never changes, belongs to nobody else ever), `X-Idp-User` (username, or the e-mail address of who has none),
  `X-Idp-Name`, `X-Idp-Email`, `X-Idp-Groups`, and up to four more names for an app that wants them called otherwise, like `Remote-User`. An app that keeps something for
  each person should go by `X-Idp-Id`: an e-mail address can belong to somebody else after a while. A username never does.
- `X-Idp-Assertion` is a one-minute token for this
  host, signed by the outpost, for apps that want proof that a request came
  through the proxy. Its keys: `https://<host>/.idp/keys`.
- **Paths without sign-in** (health checks, an app's API with keys of its own) are listed per
  host, exact (`/health`) or with everything below (`/api/*`). The list in the administration shows them as open. The outpost cleans no path: it cannot know how the app would.
  Whatever has two readings (`..`, `//`, `%2F`, `;`, a second escape) is not free and needs a sign-in.
- **WebSockets** are checked when they open. The outpost cannot cut them later: one that is open goes on after its session has ended, until the app or the proxy closes it.
- **Outpost down:** the proxy answers with an error of its own, 500 or 502. It never lets through, not even to what is free. If the outpost is there and silent, that takes 3 seconds
  with the examples for nginx and Caddy; Traefik waits 30 and cannot be told otherwise. nginx makes a 500 of the outpost's 400 and 503, too: `auth_request` knows only 401 and 403.
- **Stolen:** remove it. Its sessions end, idp stops talking to it, and new sign-ins
  for its hosts fail. The apps behind it must count as compromised, because it was their
  door.
- **With [two instances](instances.md)** it finds idp at both addresses of the internal name. One that refuses at once is passed over. One that is silent holds up the
  questions for hosts for 4 seconds; the kit's own requests have no such limit yet and wait their whole 10 seconds, so nobody new gets in at that moment
  while the dead address is asked first. Whoever is signed in does not notice.

### Setting one up

1. idp needs an [internal address](configuration.md#internal-address), and the machine of the proxy has to reach it.
2. *Administration → Outposts → Add an outpost*: idp shows a line. It works once, for 15 minutes, and carries the fingerprint of idp's own CA, so the outpost knows
   whom it talks to. The outpost makes its key itself; nobody carries a secret.
3. On the machine of the proxy: [`deploy/outpost.yml`](../deploy/outpost.yml), with the line in `.env`. Without a container: `idp outpost` with the
   [settings](configuration.md#an-outpost). The page goes on by itself when it has joined.
4. *Guard a host*, then on the page of its program: who may use it.
5. The proxy, as below. Then look: the app opens after a sign-in.
6. Look also at what **the app receives** (its log, or for a moment a program in its place that shows its headers), once at a free path and once signed in, with the cookie from the browser:
   `curl -H 'X-Idp-User: somebody' -H 'Remote-User: somebody' https://<host>/health`. *somebody* must not arrive there. The answer to `curl` alone says nothing: without a session, a
   path that is not free gives 401 in any case.

If the file is lost, *Make a new line*: the hosts stay, and everybody signs in once more.

### The reverse proxy

Five things, whichever proxy it is:

1. Every request to the app is asked about first, also those of other `location`s. Only `/.idp/` goes to the outpost itself.
2. **What the client sends under the names of the headers is taken away before**, and set only from the answer. Without this anybody is anybody (T22). Apps that run behind
   CGI, WSGI or PHP read `X_Idp_User`, `X-Idp_User` and `X.Idp.User` like `X-Idp-User`. If one of these reaches the outpost, it answers 400. It cannot do that for the names
   as they are: it cannot know whether the proxy replaces them.
3. The app listens to the proxy only.
4. The host and the address come from the request as the proxy has understood it, not from headers as they came.
5. **A connection becomes a WebSocket or stays what it is.** With `Upgrade: h2c`, an app that speaks HTTP/2 without TLS gives the client a connection on which the proxy asks nobody any more:
   one free path is enough for that, and everything behind it is open.

The examples guard `wiki.example.org`; the app is at port 3000 and reads `Remote-User`. They ran like this on 2026-12-26 in front of an app that shows what it receives, with nginx 1.30.9,
Caddy 2.11.7 and Traefik 3.8.3. You add the certificates.

**nginx** drops names with `_` or `.` by itself, unless `underscores_in_headers` or `ignore_invalid_headers` say otherwise. What stands in the `server` counts in every `location` that has no `proxy_set_header` of its own; one that has some needs them all.

```nginx
# A connection may become a WebSocket and nothing else.
map $http_upgrade $idp_upgrade {
    default        "";
    ~*^websocket$  websocket;
}
map $idp_upgrade $idp_connection {
    default  upgrade;
    ""       "";
}

server {
    listen 443 ssl;
    server_name wiki.example.org;

    auth_request /.idp-auth;
    auth_request_set $idp_to        $upstream_http_x_idp_location;
    auth_request_set $idp_id        $upstream_http_x_idp_id;
    auth_request_set $idp_user      $upstream_http_x_idp_user;
    auth_request_set $idp_name      $upstream_http_x_idp_name;
    auth_request_set $idp_email     $upstream_http_x_idp_email;
    auth_request_set $idp_groups    $upstream_http_x_idp_groups;
    auth_request_set $idp_assertion $upstream_http_x_idp_assertion;
    error_page 401 = @idp;

    # An empty value takes away what the client sent.
    proxy_set_header Host            $host;
    proxy_set_header X-Idp-Id        $idp_id;
    proxy_set_header X-Idp-User      $idp_user;
    proxy_set_header X-Idp-Name      $idp_name;
    proxy_set_header X-Idp-Email     $idp_email;
    proxy_set_header X-Idp-Groups    $idp_groups;
    proxy_set_header X-Idp-Assertion $idp_assertion;
    proxy_set_header Remote-User     $idp_user;
    proxy_set_header Upgrade         $idp_upgrade;
    proxy_set_header Connection      $idp_connection;
    proxy_http_version 1.1;

    location / {
        proxy_pass http://127.0.0.1:3000;
    }

    location = /.idp-auth {
        internal;
        auth_request off;
        proxy_pass http://127.0.0.1:8870/auth/nginx;
        proxy_pass_request_body off;
        proxy_set_header Content-Length "";
        # $host, never $http_host: that one is what the client says, also if it
        # has asked for another host.
        proxy_set_header X-Original-URL    $scheme://$host$request_uri;
        proxy_set_header X-Original-Method $request_method;
        proxy_connect_timeout 1s;
        proxy_read_timeout 3s;
        # Whoever is in many groups has long headers.
        proxy_buffer_size 16k;
        proxy_buffers 4 16k;
    }

    # ^~: before every location with a pattern.
    location ^~ /.idp/ {
        auth_request off;
        proxy_pass http://127.0.0.1:8870;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-Host  $host;
    }

    location @idp {
        auth_request off;
        # Not a page: a script gets the 401.
        if ($idp_to = "") {
            return 401;
        }
        return 302 $idp_to;
    }
}
```

At a port other than 443, `$host:$server_port` in both places.

**Caddy** drops names with `_` or `.` by itself from 2.11.6 on. The lines for them are for older ones; they were tried with 2.6.2.

```caddyfile
wiki.example.org {
	# What the client sends goes first, however it is written.
	request_header -X-Idp*
	request_header -X_Idp*
	request_header -X.Idp*
	request_header -Remote-User
	request_header -Remote_User
	request_header -Remote.User

	# A connection may become a WebSocket and nothing else; and whatever a client
	# names in Connection would not reach the app.
	@socket header_regexp Upgrade (?i)^websocket$
	@other not header_regexp Upgrade (?i)^websocket$
	request_header @socket Upgrade websocket
	request_header @socket Connection Upgrade
	request_header @other -Upgrade
	request_header @other -Connection

	handle /.idp/* {
		reverse_proxy 127.0.0.1:8870
	}
	handle {
		forward_auth 127.0.0.1:8870 {
			uri /auth/forward
			copy_headers X-Idp-Id X-Idp-User X-Idp-Name X-Idp-Email X-Idp-Groups X-Idp-Assertion Remote-User
			transport http {
				dial_timeout 1s
				response_header_timeout 3s
			}
		}
		reverse_proxy 127.0.0.1:3000
	}
}
```

**Traefik** from 3.7.13 on. Older ones do not know `aliasHeadersStrategy` or pass on `Upgrade: h2c`.

```yaml
# traefik.yml
entryPoints:
  websecure:
    address: ":443"
    http:
      tls: {}
      # Names with _ or . go, whoever sends them.
      aliasHeadersStrategy: delete
```

```yaml
# In a file of the file provider
http:
  middlewares:
    idp:
      forwardAuth:
        address: http://127.0.0.1:8870/auth/forward
        trustForwardHeader: false
        # What the client sent under these names goes.
        authResponseHeaders: [X-Idp-Id, X-Idp-User, X-Idp-Name, X-Idp-Email, X-Idp-Groups, X-Idp-Assertion, Remote-User]
  routers:
    wiki:
      rule: Host(`wiki.example.org`)
      middlewares: [idp]
      service: wiki
    wiki-idp: # its rule is longer, so it comes first
      rule: Host(`wiki.example.org`) && PathPrefix(`/.idp/`)
      service: outpost
  services:
    wiki:
      loadBalancer:
        servers: [{ url: "http://127.0.0.1:3000" }]
    outpost:
      loadBalancer:
        servers: [{ url: "http://127.0.0.1:8870" }]
```

### Linking outposts to each other

If all data that an outpost gets were signed by idp and addressed to it, one outpost could
pass on what is meant for another without being able to read keys or change
anything; it could only delay, and delay is what freshness limits. That would make chains
possible for a site that cannot reach idp directly. Mostly every machine can reach it,
through a VPN if need be, so this is not built until such a site exists: events are signed today,
hosts and rights are not.

## A proxy that asks by itself

edgegate, the author's reverse proxy, ends TLS on its nodes; that is where outposts belong. Should edgegate
**be** the outpost? This page recommended the outpost beside it, so that a bug in the sign-in cannot reach the program that repairs everything. Jean decided
otherwise: no further program to run. edgegate answers the worry with a process of its own that has none of edgegate's rights. The table holds for any proxy that can sign people in
with OpenID Connect itself.

| | Behind such a proxy | Behind another one |
|---|---|---|
| Who asks for the sign-in | the proxy itself, for each host whose access rule says so | `idp outpost`, as described above |
| At idp | **one** ordinary [program](services.md) for all hosts | an outpost, and a program for each host |
| Who may in | groups, named in the proxy's rule | *Who may use it*, for each host |
| Hears of a sign-out or a suspension | by back-channel logout, in seconds | by the [watch](confirmed-sign-in.md), in about a second; and closes if it has heard nothing for too long |
| The signed assertion for the app | no; a secret of the host instead | yes |

One host never gets both.

## When idp's machine dies (W3)

Until 2026-12-26 a standby stood here: a copy of the database on a second machine, raised by hand, with the sealing key fetched from the safe. It became a plan of its own: a complete
second instance, handed over to by command and later by itself. [Instances](instances.md), [spec 013](../specs/013-instances/spec.md).

Without one, restoring the backup is the answer
([operations](operations.md#backup-and-restore)). Services bridge the time with their copies.
