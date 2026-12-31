# The channel

`proto/idp/v1/channel.proto` is the contract, this says what goes around it. idp-kit has a copy of the file.

## Opening

```text
POST /idp.v1.ChannelService/Open        only at the internal address, HTTP/2
Authorization: Bearer <token of the program, scope `channel`>
```

The token comes from `/oauth/token` with `client_credentials`, as the one for events. An older idp refuses the scope with `invalid_scope`; then the program tries again every 10 minutes.

```mermaid
sequenceDiagram
    participant A as Ada, at idp
    participant I as idp
    participant F as Field Notes
    F->>I: Open: hello, I can be asked about notifications
    I-->>F: welcome
    loop every 20 s
        F->>I: beat
        I-->>F: beat
    end
    A->>I: what does Field Notes tell me?
    I-->>F: question 7: how do notifications go for account 0192…?
    F->>I: answer 7: only what is urgent; comments, orders …
    I-->>A: the same, as text
    Note over I: token over, program removed, idp stops:<br/>idp ends the stream, and the program opens a new one
```

- The first message of the program is `hello`. Anything else ends the stream with `invalid_argument`.
- Questions have numbers. Answers may come in any order; one with an unknown number is dropped.
- A message or a field that a side does not know is ignored.
- **A channel lives as long as its token, 10 minutes.** Then idp asks nothing new over it, waits for the answers that are under way, and ends it. The program opens the next one at once. A question that comes in between waits for
  it, within its 3 seconds.

## Devices

Since [019](../../019-devices-of-programs/spec.md). A program that shows news on phones and browsers says `with_push`, how many of them this person has signed up (`devices`), and with each kind whether they show it (`push`).

- Changing that is the question `push` (`AskPush`), with the kind and *yes* or *no*. The answer is the same as for the others: how all go then.
- It is a question of its own, not a field more in `way`: an older kit would ignore the field, do the rest, and idp would say that it is done. A question that it does not know it leaves without an answer, and then idp says that nothing was changed.
- Signing a device up and off happens in the program. idp learns the number, and nothing else about them.

## Refusals of the program

| Code | When | The page |
|---|---|---|
| `NO_ACCOUNT` | nobody there belongs to this account | "You have no account there yet" |
| `NOT_ALLOWED` | its rules do not allow this choice | the text of the program |
| `NOT_NOW` | something is broken there | as if it were away |

## What idp accepts of an answer

Lengths are cut, not refused: name 60, sentence 200, heading 60 characters, one line each. At most 40 kinds and 20 lines about what always comes. Without a name it counts as its `kind`. A way that is not among the ones to
choose from makes the kind drop out. At most 99 devices, and none of a program without `with_push`. `page` is a path of the program (`/…`, not `//…`) and is put behind the address that idp has for the program.
