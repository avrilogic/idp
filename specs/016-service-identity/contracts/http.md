# Service identity, on the wire

Two things are new: the proof with which a program comes to another one, and format 3 of the bundle, by which the other one can check it. **idp has no new endpoint**, and is not asked when two programs speak
with each other. The kit does all of this for Rust and Go ([how](https://github.com/avrilogic/idp-kit/blob/master/docu/use.md#another-program-that-comes-for-itself)).

## The proof

```http
GET /pages HTTP/1.1
Host: notes.example.org
Authorization: Bearer eyJ…
```

A JWT that *Digest* signs with the private key that it made when it was connected, the one with which it proves itself to idp. A new one for each call, also for a call that is repeated.

| Part | | |
|---|---|---|
| `typ` in the header | `idp-program+jwt` | an ID token, an event, a DPoP proof or an assertion for idp is none |
| `alg` in the header | `ES256` | the only one. Whoever checks takes it from the key and not from here |
| `iss`, `sub` | `digest` | the id at idp of the program that asks; both the same |
| `aud` | `https://id.example.org/programs/field-notes` | one text, no list: idp's issuer, `/programs/`, the id of the program that is asked |
| `iat`, `exp` | now, and 60 s later | more than 60 s apart: refused |
| `jti` | 32 random bytes, base64url | counts once |

- **There is nothing at the address in `aud`**; it is a name. It can never be the issuer itself, which is the only audience that idp takes for an assertion.
- **The one that asks builds `aud` out of its own settings**: the issuer it is connected with, and the id of the other one that an administrator has entered. Never out of anything that the other side has answered (T62).
- **idp refuses this `typ`** wherever a program proves itself to idp, so a proof that somebody has got hold of is worth nothing there.

## In the bundle, format 3

`POST /permissions/bundle` with `reads=3`. With `reads=2` or `reads=1` the answer is what it always was, byte for byte. New in it:

```json
"audience": "https://id.example.org/programs/field-notes",
"programs": {
  "digest": {
    "name": "Digest",
    "keys": [{ "crv": "P-256", "kty": "EC", "x": "…", "y": "…" }],
    "roles": [{ "id": "0193b2…", "role": "reader" }]
  }
}
```

- `audience` is what `aud` of a proof for this program has to be, letter by letter.
- `roles` has the form of `people`: `id` of the grant, name of the role, and `until` in seconds if it ends.
- **Only programs that have a role here which counts now, and a key on P-256.** No key, no entry. Without any, `programs` is `{}`.
- `keys` are all that count at idp now: one after *Connect anew*, two for a while after a new key by hand.
- What everybody has, and what people get by a group or by being let in, is not for programs, and stands in no `roles` of theirs.
- `rules` with `"who": "everybody"` and with `"who": "keys"` hold for programs, too. There is no way to name a program in a rule.
- `reads=3` says two things: that the kit can read it, **and that the program lets others in**. Until it has asked like this, idp refuses to give a program a role in it. The kit sends it only when the program has switched that on.
- `programs_used=<id> <id> …` in the form of the next question, beside `used=` for keys: the programs that were let in here since the last one. idp keeps the time for its pages. Unknown ones are ignored.

A role that is given or taken, a new key, a new name, and a program that is removed ring the bell like everything else: whoever waits has the new bundle within two seconds.

### What the program that answers does

1. `Authorization: Bearer`, three parts, `typ` is ours. Else it is not for this: a [key of idp](../../006-machines-and-agents/contracts/http.md#a-key), or something of the program's own.
2. Find `iss` in `programs`. Not there: fetch the bundle once, at once, **once a second at most for all together**; then no.
3. The signature fits one of `keys`. None: like 2, for the program may have been connected anew a moment ago.
4. `sub` is `iss`; `aud` is `audience`; `exp` is at most 60 s after `iat`. Clocks may be 60 s apart.
5. `jti` was not there yet. It is remembered until the proof is over in any case, and only from here on: whoever has no role cannot fill the memory.
6. Ask the rights for the program, never for a person. Too old for this level: *away*.
7. Remember the id for `programs_used=`, and send it once with the next question.
8. **Which of its data the program reaches, it says itself.** A role says what may be done, not with whose data; until the program has said it, the answer is: none.

401 if the proof is none that counts, 403 if the rights say no, 503 if only idp could say.

| A question about a program | Answer |
|---|---|
| `person_only` | no |
| `proof` in the manifest (signed in lately, second factor) | no, and never "needs": a program signs in nowhere |
| a rule with a network | met or not, by the address the call comes from |
| a rule about how somebody signed in | never met |

Traps:

- **Changing from format 2 to 3** is like changing [from 1 to 2](../../006-machines-and-agents/contracts/http.md#what-the-kit-does): one version counts for all formats, so whoever holds a lower format than it reads asks without `have`.
- idp takes `reads` from the last question. If an older image runs again, its bundle has no programs, and nobody can be given a role for one until the newer one asks again. What was given stays.
- Several copies of a program each remember on their own which `jti` they have seen, and one that has just started has seen none (T61).
