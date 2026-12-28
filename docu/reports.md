# Reporting problems

Whoever is signed in can say what is broken, missing or unclear: user menu → *Report a problem*. idp passes it on to
[postgate](https://jeanavril.com/projects/postgate), an inbox for the reports of many programs, and keeps nothing of it. postgate is by the same author and not
public so far. Without it leave the settings below empty, and nobody sees any of this.
[Spec 014](../specs/014-reports/spec.md).

```mermaid
sequenceDiagram
    participant B as Browser
    participant I as idp
    participant P as postgate
    participant M as Mail server
    B->>I: ReportService.SubmitReport
    Note over I: rules, 10 an hour for each person
    I->>P: SubmitReport, with the key of idp
    P-->>I: number
    I-->>B: #12
    loop every minute
        I->>P: PullUpdates after the last one read
        P-->>I: answer, id of the account
        I->>M: mail to the person
    end
```

## Switching it on

Make a tool in postgate and a key for it, then set both of these. Without them the entry is not in the menu, and the call is
refused.

| Variable | Value |
|---|---|
| `IDP_POSTGATE_URL` | where idp reaches postgate, e.g. `https://postgate.example.org` |
| `IDP_POSTGATE_KEY` / `_FILE` | the key of the tool (`pgk_…`) |

If postgate has a certificate of an internal CA, idp has to know it: `SSL_CERT_FILE` ([configuration](configuration.md)).

## What postgate gets

| | |
|---|---|
| kind, title, description | always |
| picture | if the person adds one: a screenshot, a file, or pasted. The browser makes a small JPEG of it, so nothing hidden in a photo goes along |
| page and browser | if the box is ticked. The dialog shows both, word for word. Of the page only the path: what follows a question mark may be a link that opens something ([T60](threat-model.md)) |
| who | the ids of tenant and account, no name and no address |

Limits are in `backend/crates/core/src/report`. The log of idp does not name reports: nothing changes here.

## Answers

An answer written in postgate reaches the person at the bell and by mail, at the address they [chose](notifications.md). Without a mail server the
answers stay in postgate. A change of the state without a text sends no mail. Answers older than three days are passed over, or
all of them would go out once more after a [restored backup](operations.md#backup-and-restore).

With [two instances](instances.md) the one that writes does it; both need the settings.
