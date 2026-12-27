# What a program sends and gets

Two endpoints for programs, at the **internal address only** ([programs](../../../docu/programs.md)), like everything a program asks for itself. A program proves itself
as at the token endpoint: secret or signed assertion, the same function. Everything else (giving roles, rules, the preview) is Connect for administrators, listed in
the [plan](../plan.md#contract).

## `POST /permissions/manifest`

At every start. Form: `manifest=<the manifest as JSON>`, at most 256 kB, converted from YAML when the program is built. A form like everywhere else here, so that a program with a
key of its own can prove itself in it, too.

| Answer | Body | Means |
|---|---|---|
| 200 | `{"state": "accepted", "version": 13}` | counts, or counted already |
| 200 | `{"state": "waiting", "version": 13, "accepted": 12}` | gives somebody more; 12 goes on until an administrator says yes |
| 200 | `{"state": "older", "version": 11, "accepted": 12}` | nothing changes |
| 401 | | not this program, or one that keeps nothing secret |
| 409 | `{"error": "same version, other content"}` | the version must go up |
| 409 | `{"error": "other software", "accepted": "field_notes"}` | the key belongs to a program that runs other software |
| 422 | `{"errors": [{"at": "/roles/editor/actions/0", "says": "there is no action page.edt"}]}` | all mistakes at once, each with its place |
| 503 | `{"error": "rights are being changed; send it again"}` | too much is changing at the same time |

A program starts whatever the answer is. An error is logged and shown at idp on the program's page; the accepted version goes on.

## `POST /permissions/bundle`

Form: `have=4.118` (left out at the first time), `wait=25` (0 to 25 seconds), `mode=compare` or `idp`, `reads=1` (highest format the kit understands; 2 brings [keys](../../006-machines-and-agents/contracts/http.md#in-the-bundle-format-2)),
`where=known` if the program passes the address of whoever asks (left out otherwise; anything else is refused). It is shown on the program's page and changes nothing by itself: see `rules` below.

| Answer | Means |
|---|---|
| 200, a bundle | something newer than `have` |
| 204, header `idp-bundle: 4.118` | nothing newer; what is there counts as fresh from now on |
| 401 | not this program. The kit goes on with its copy until it is too old |
| 404 | no manifest accepted yet |
| 400 | something in the form cannot be read; also `reads` below the format that idp writes |
| 429 | more than four of this program are waiting already |

What the kit does with it:

- `(epoch, version)` lower than its own: refused and logged, the own one stays, and nothing counts as fresh.
- A field or value it does not know: the same. It must not guess what a new kind of rule would have taken away.
- Taken: kept in memory and in the program's store, in this order: store, then memory.
- Not reached: again after 1 s, 2 s, … at most 30 s, with some chance in it.

### The bundle

Made up from [example.manifest.yaml](example.manifest.yaml), with everything of cuts A to C.

```json
{
  "format": 1,
  "program": "field-notes",
  "epoch": 4,
  "version": 119,
  "manifest": 12,
  "fresh": { "manage": 900, "other": 86400 },
  "help": ["Ada"],
  "actions": {
    "notebook.read": { "level": "read", "on": ["notebook"] },
    "page.edit": { "level": "change", "on": ["page", "notebook"] },
    "notebook.delete": { "level": "change", "on": ["notebook"], "proof": "again" },
    "everything.export": { "level": "read", "proof": "second_factor" },
    "people.manage": { "level": "manage", "person_only": true }
  },
  "things": { "notebook": [], "page": ["notebook"] },
  "roles": {
    "reader": ["notebook.read"],
    "editor": ["notebook.read", "page.edit"],
    "admin": ["notebook.read", "page.edit", "notebook.delete", "everything.export", "people.manage"],
    "own:night_shift": ["notebook.read", "everything.export"]
  },
  "everyone": ["reader"],
  "people": {
    "ada": [{ "id": "g1", "role": "admin" }],
    "bob": [{ "id": "g2", "role": "editor", "until": 1814313600 }],
    "cleo": [{ "id": "g3", "role": "editor", "on": { "kind": "notebook", "id": "42" } }],
    "dan": []
  },
  "rules": [
    {
      "id": "r1",
      "who": "everybody",
      "what": { "level": "manage" },
      "unless": [{ "network": ["192.168.0.0/16", "10.0.0.0/8"] }, { "signed_in_with": "passkey" }]
    },
    {
      "id": "r2",
      "who": { "people": ["dan"] },
      "what": { "actions": ["notebook.read"] },
      "unless": [{ "signed_in_within": 900 }]
    },
    { "id": "r3", "who": "keys", "what": { "everything": true }, "unless": [{ "network": ["192.168.0.0/16"] }] }
  ]
}
```

- `people`: the key is the `sub` as in the ID token (shortened here to first names). Whoever may use the program is there, with an empty list if they were only let in. Whoever is not there
  may do nothing.
- `roles` are flat: `includes` is resolved. An action that a new manifest has no more stays in `actions` and in its roles for 90 days, so that an older image still works.
- `help`: the names of idp's administrators whose accounts are open.
- `everyone`: the program's roles for everyone, and those given to everybody. The name of a role of our own is `own:<id>`.
- `what`: `{"level": "manage"}`, `{"level": "change"}` (that and `manage`), `{"everything": true}` or `{"actions": […]}`.
- `who`: `"everybody"`, `{"people": […]}` with groups resolved, or `"keys"` (keys and agents, not their owner in person).
- `rules`: those about this program. **A `network` is there only if an administrator has said that the program knows where people are** (FR-319); else that condition is left out, and if it was the only one, the list is empty.
- `unless`: one of them is enough. `network`, `signed_in_with` (`second_factor`, which a passkey is as well, or `passkey`), `signed_in_within` (seconds). An empty list: never.
- A grant that has ended is left out at the next change; until then `until` ends it to the second.
- Order and spelling are fixed (keys sorted), so that idp sees by the content whether something changed.

## What the program says when it asks the kit

```text
who:    sub · in person, or by a key (then: the key's own list of actions, or "all of its owner's")
action: page.edit
thing:  kind and id, and the things it lies in, nearest first; or none for the whole program
now:    client address · when they last signed in · with what (password | second_factor | passkey) · the time
```

Whatever is unknown is left out. Left out means: not met.

**For a key, when and with what its owner signed in counts as unknown, whatever the program says.** Else a key would satisfy "signed in lately" because its owner happens to be there. This came out when
the cases were played through on paper. An IPv4 address written as IPv6 (`::ffff:192.168.1.4`) is the IPv4 address.

An answer about an action that is asked for with the wrong thing (a kind that is not in `on`, a thing without what the manifest says it lies in, or none at all although `on` is
set) is *no: mistake*. For the whole program a grant on one thing never counts; for a thing a grant for the whole program does.

[cases.json](cases.json) has a first set of questions and answers about the bundle above. It moves to `idp-kit` and grows there; both languages run it.

## Limits

| What | Limit | Why |
|---|---|---|
| Actions, roles, own roles, kinds of things | 300, 50, 50, 50 | against mistakes; our largest program has 24 |
| Manifest | 256 kB | |
| Waiting questions of one program | 4 | two instances while a new image starts, and some room (T28) |
| Rules | 100 in all programs together | more cannot be read by anybody |
| People | none; tried with 10,000: under 2 MB and under 1 s is the aim | beyond that the kit needs differences, not the whole. *Later* |
