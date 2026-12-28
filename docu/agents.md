# Keys and agents

How something works in your place: a script, or an agent such as Claude. The first part is for whoever uses programs, the rest for whoever writes one. The
reasons are in [accounts](accounts.md#machines-and-agents), the exact forms in [the contract](../specs/006-machines-and-agents/contracts/http.md).

## For you

A key is not a second you. It may do what you chose for it **and** what you may do yourself, whichever is less. Take a role away from Ada, and her agents lose it in the same second.

| You want | Do |
|---|---|
| Claude, or another app, to use a program | add the program's address in the app. It sends you to idp, where you choose what it may do and for how long. Nothing has to be copied |
| a script, or an app that knows no such way | *Account → Keys and agents → Make a key*. The key is shown once. Put it where the script keeps its secrets, not into a chat and not into a repository |
| to see what it does | the same list: what it may do, until when, when it was last used |
| to answer an agent that asks for more | the same list. *Allow* gives that one thing. If you cannot do it yourself, it says which role contains it and who can give it to you |
| a new secret | *⋯ → New secret*. The old one goes on for a day if you want, so that nothing stands still |
| it to stop | *⋯ → End*. It counts within two seconds |

**Before you say yes to an app**, look at two things: did you start this yourself just now, and is the host in the title where the app comes from? What it calls itself, anybody can write. If somebody sent you the link, say no.

- A key ends on the day that you choose; *No end* lets it go on until you end it. Look through the list from time to time: it says when each one was last used. An app that connected itself always has an end, after a year at most.
- You choose *Only look*, *Look and change*, or single things. The first two follow the program: what a new version adds counts at once, and **so does an action that a new version calls *read* and no longer *change***, for keys that may only look. What manages (people, settings) is never part of the first two; it has to be chosen by name, and some things no key can do at all.
- One key can be for several programs. Each of them sees it when it is used, so one that is broken into could use it at the others. **One key for each program is better**; an app that connects itself always gets one of its own, and never another program.
- Making a key, letting it do more, a new secret and connecting an app ask you to sign in once more if you have not done so for 15 minutes, and send you a mail.
- Whoever sets a new password by mail or by an administrator loses all keys: somebody else may have made them. After an ordinary change of the password they stay. Look through the list then.

## For a program with an MCP server

You need roles from idp ([permissions](permissions.md)): without a list of actions idp cannot say what *only look* means, and does not offer the program. The first list waits for an administrator's yes if it gives anybody anything. Everything that has to do with keys is then
the same for keys and for connected apps; your program cannot tell them apart and does not have to.

```mermaid
sequenceDiagram
    participant A as App of the agent
    participant P as Your program
    participant B as Browser of Ada
    participant I as idp
    A->>P: POST /mcp
    P-->>A: 401, resource_metadata=…
    A->>P: /.well-known/oauth-protected-resource/mcp
    P-->>A: authorization_servers: [https://id.example.org/agents]
    A->>B: opens /agents/authorize with its client_id, PKCE, resource
    B->>I: Ada signs in, chooses, says yes
    I-->>P: bundle with the hash of the new token (rings at once)
    I->>B: back to the app with a code
    A->>I: /agents/token: code, verifier
    I-->>A: token for an hour, and one to renew it
    A->>P: POST /mcp with the token
    P->>P: hash known? then the rights of Ada, cut to the limit of the key
```

What the program itself has to do:

1. **Read the bundle in format 2** and check keys against it. That is the kit's work ([what it does](../specs/006-machines-and-agents/contracts/http.md#what-the-kit-does)).
2. **Say where to connect.** `GET /.well-known/oauth-protected-resource/mcp` (RFC 9728), open to everybody:

   ```json
   {
     "resource": "https://notes.example.org/mcp",
     "authorization_servers": ["https://id.example.org/agents"],
     "scopes_supported": ["read", "change"],
     "bearer_methods_supported": ["header"]
   }
   ```

   `resource` has to lie at the origin of one of the program's redirect addresses at idp: that is how idp knows which program is meant. Two programs at the same origin cannot be told apart, and neither gets connections.
3. **Answer without a key, or with one that opens nothing**, with 401 and
   `WWW-Authenticate: Bearer resource_metadata="https://notes.example.org/.well-known/oauth-protected-resource/mcp", scope="read"`. An app begins or renews its connection because of that. With a key that is not
   enough: 403 with `error="insufficient_scope"`.
4. **Write down who did it**: "Ada (agent: claude)" or "Ada (script: backup)", the name of the key beside the name of its owner. Both come from the bundle.
5. **Take a key only from the header** `Authorization: Bearer`, never from the address: addresses end in logs. And never as a session: what a browser sends by itself and what a script brings are two doors.

An agent that is refused can be told how to ask: `POST https://id.example.org/agents/wish` with its key and `{"resource": "https://notes.example.org/mcp", "action": "page.edit", "why": "…"}`, where `resource` is the one of 2. A tool of the MCP server that does it for the agent is the shortest way. The words for *why* are shown to the owner as
the agent's own.

### Which apps can connect

The app needs an address at which it says what it is ([client ID metadata documents](https://datatracker.ietf.org/doc/draft-ietf-oauth-client-id-metadata-document/)), which the MCP standard asks for since 2026-07-28, and one of:
a program on the person's computer that listens at `localhost`, or a server with an `https` address.

| Not possible | Instead |
|---|---|
| Apps that want to register themselves (RFC 7591) | a key by hand. Such a door writes rows for anybody |
| Apps that run in a web page only | the same: idp answers no page of another site |
| Own schemes such as `claude://` | `http://localhost`: any program on a computer can claim a scheme |
| An app inside the house, at a private address | a key by hand: idp fetches no document from the inside (T48) |

## A program that works for itself

A key works in place of somebody. A program that fetches something every night does not: it would hang on what Ada may do, end with her account, and stand in the logs as Ada. Give it
[a role of its own](programs.md#a-program-in-another-one) instead. No secret has to be carried for it.

| Works for | Gets |
|---|---|
| you: an agent, a script of yours, an app that you connected | a key |
| itself: one program that is connected with idp and uses another one | a role, given by an administrator |

## For a program without the kit

A program that has roles at idp, but no kit in its language, can ask for each decision over [AuthZEN](../specs/006-machines-and-agents/contracts/http.md#authzen), at the
internal address. It has to know whose request it is already; for a key it still needs the bundle, since only that has the hashes. Every question is a call: for lists there is `/access/v1/evaluations`.

## When it does not work

| | |
|---|---|
| The program is not there when making a key | it takes no roles from idp yet, its kit does not read keys, or you may not use it |
| *The app from claude.ai cannot be connected*: "no program here that you may use and that knows keys has this address" | one of three: `resource` is not at the origin of a redirect address of the program, the program does not read keys yet, or you may not use it |
| A new key is refused | the program has not got it yet: its kit asks at once when it sees a key that it does not know. If it goes on, the program does not reach idp (*Health*) |
| An app has to be connected again and again | it showed an old secret, or went on with two of them, then you got a mail; or its time was over, which you choose when you say yes (three months, unless you choose something else) |
| After a restore | all apps have to be connected again; keys that were changed after the backup are gone, too |
