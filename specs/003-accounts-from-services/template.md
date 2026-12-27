# What the starter template does with it

For [002](../002-confirmed-sign-in/spec.md) and [003](spec.md) together, the same in Go and Rust. The protocol is in idp-kit; here is what a service keeps and decides. 2026-12-26

| | Decided | Why |
|---|---|---|
| K1 | `accounts.kept_by` holds the issuer, empty means *here*. Who it is there stays in the link (`identities`), as before. *Linked* and *kept* are two things: a linked account has its password here as well, a kept one has none | FR-205: one column more, no id changes, no other table is touched |
| K2 | Whoever opens an account by coming from idp is kept by idp from the first moment. Accounts from other providers stay kept here | They never had a password here |
| K3 | **One form.** Address and password are looked up among the accounts kept here. Nothing right there: the same is asked at idp, if this service may do so. One answer for everything that is wrong. An address that is kept here is never asked at idp | US1. The password of an account here does not go to idp because of a typing mistake |
| K4 | The address is unique among accounts kept here only | FR-116: at idp two people can swap addresses |
| K5 | Name and address of a kept account come from the watch (`claims`) and cannot be changed here; the page says *kept by <host>* | FR-210 |
| K6 | A session keeps idp's `sid`. Each request asks the watch, in memory: by `sid`, or by account for sessions that began with a password here and belong to a linked account. *Over* deletes the session, *Rests* is a 503 and keeps it, *Closed* refuses. While idp has not been heard for 15 minutes, what manages is refused for them, and the page says why | FR-117; the table in the kit's guide |
| K7 | Moving: a button beside the account, own password again, then to idp. The way back does everything in one transaction, and only with the purpose in the token. The browser's cookie decides whose way it is (US2.5) | T25 |
| K8 | Going back: a button, to idp and back, then a page that asks for a password for here. Until that is set, the account stays kept by idp; the page can be left | US4; no moment without a way in |
| K9 | A new password for a kept account goes through idp, from the same page and form as for one kept here. If idp says so, the page leads there | US3 |
| K10 | Whoever may manage accounts is reported as administrative, in the move and in the comparison, unless the rights come from idp | FR-216 |
| K11 | `create-admin --for 24h`: the account has an end; after it, signing in and sessions are refused, and the next start of a session of anybody deletes it. It is never linked with anything | FR-118: the way in when idp is away |
| K12 | `take-accounts-back`: every account that idp keeps gets a password of its own, printed once with its address, is kept here again, and its sessions end. If two have the same address, the later one is named and left alone. It asks nobody, idp least of all | US4.3 |
| K13 | Without a connection nothing of this exists: no watch, no page, no word about it | FR-113 |
