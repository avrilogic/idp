# Changelog

What changed for people who run idp or connect a program. The rules for the numbers: [docu/releases.md](docu/releases.md).

## Not released yet

- **The backup after an update is there again.** An instance that took over the writing and brought the tables up to date in the same second had only the
  backup from before: the one with the new tables was refused, since both had the same name, and came the night after. Now it waits for the next second.

## 1.1.0 (2026-12-28)

- **A key for an agent may have no end**, like one for a script: *No end* under *How long*, also for a key that is there already. 90 days stay what a new key
  begins with, and a day may lie further away than a year. Apps that connect themselves still get an end, after a year at most.

## 1.0.0 (2026-12-27)

The first version with a number. It has run every day since 2026-12-24 with the author's own programs.

- **Accounts**: password, passkeys, codes of an app, recovery codes, Google; invitations and recovery by mail; sessions as a map; a photo; four
  looks in six colours, light and dark.
- **OpenID Connect provider** for finished software: code flow with PKCE, back-channel logout, pushed requests, `private_key_jwt`. Passes the basic
  tests of the OpenID Foundation's suite.
- **Confirmed sign-in** over a second channel, for programs with idp-kit: who is signed out or suspended is out everywhere within about a second.
- **Rights**: programs say what can be done in them; roles, groups and rules; "why may they?"; trying a role with fewer rights.
- **Connecting a program with one line**, or letting it ask; no secret to copy.
- **Accounts from programs** move to idp and back, with their password.
- **Keys for agents and scripts**, less than their owner may; apps with MCP connect themselves.
- **Outposts** put the sign-in before apps that have none.
- **Two instances** with a witness: one takes the place of the other, by command or by itself.
- **Backups** encrypted, with a journal every minute; restore, emergency access, change of all keys.
- **Reports**: *Report a problem* in the user menu goes to [postgate](docu/reports.md), and the answer comes back by mail.
