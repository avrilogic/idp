# Plan: One mail for several changes

**Date**: 2026-12-31 | **Spec**: [spec.md](spec.md)

## Decisions

| Question | Taken | Why |
|---|---|---|
| What is kept while it waits | the whole mail, written out anew with each change, in the outbox | whoever sends needs to know nothing about it, also an older idp that runs beside a new one or after a step back |
| When a mail stops growing | when somebody moves `next_at`: to send it, to try again | no second mark that could disagree with the first, and an older idp does it as well |
| Which news wait | a rule beside the one about addresses, `News::may_wait` | both are about T15, and a new kind of news has to say both or it does not compile |
| How the time is chosen | from a list, 0 to 10 minutes; 15 minutes at most are fixed | a warning that can be held up for an hour is none |
| When it is sent | with the round that runs each minute | a clock of its own would have to survive restarts; a mail that waited for three minutes may wait for a fourth |
| Everything to one address: one call or one for each program | one | one confirmation, one entry, one mail, and nothing half done |
| Threats | none new. T15 names the delay and its end | |

## Parts

| | |
|---|---|
| `proto` | `AddressService.UseAddressEverywhere`; `TenantSettings.gather_minutes` |
| `core/account` | `News::may_wait`, `News::AddressEverywhere`; `Account::use_address_everywhere` |
| `core/mail` | `Service::gather`, `Growing`; `Store::grow`, one after the other for each name |
| `server` | `news.rs`: what a mail about several things says of one. `letters.rs`: the mail about several |
| Tables | migration 0028: `mails.name` and `grows_until`, `tenants.gather_minutes` |
| Page | *One address for everything* above the programs; *Mails about changes in an account* in the settings |
| Command | `idp tenant create --gather-minutes` |
