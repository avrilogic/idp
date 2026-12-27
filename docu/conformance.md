# Conformance suite

The OpenID Foundation tests providers with a [suite](https://openid.net/certification/about-conformance-suite/)
of its own. It reads the standards independently of us, which is why we run it:
by hand, when sign-in for programs has changed and before
a release. It is not in CI.

```sh
docker compose up -d db
cd backend && cargo build && cd ..
node scripts/conformance/run.mjs            # about 1 min; the first time it loads 0.8 GB
node scripts/conformance/run.mjs --keep prompt-login max-age-1    # only these, and the suite stays
```

It needs Docker Desktop and `openssl`. The script starts the suite in Docker and idp with a new
database next to it, registers the programs, plays the person at the browser, and removes everything at the
end, images too. Everything stays on this machine. The ports 8443, 8861, 8863 and 8864 must be free.

It ends with an error if a test fails, warns of something that is not in the table below, or
wants a person to look at a page and it is not the one we expect (`PAGES` in
[`run.mjs`](../scripts/conformance/run.mjs)).

## Result of 2026-12-24

Suite 5.3.6, no failure:

| Plan | Tests | Passed | A page to look at, right | Warning | Skipped by the suite |
|---|---|---|---|---|---|
| Config OP | 1 | 1 | | | |
| Basic OP, with ES256 and with RS256, each | 35 | 21 | 4 | 5 | 5 |
| RP-Initiated Logout OP, with ES256 and with RS256, each | 11 | 3 | 8 | | |
| Back-Channel Logout OP | 2 | 2 | | | |

What it led to: after signing out, idp now says so if it does not send the person on because the
address could not be checked. Until then they were left on "Signed out" without a reason.

Warnings we live with:

| Test | Warning | Why it stays |
|---|---|---|
| `scope-email`, `alternate-happy-flow` | the address is in the ID token, not only at `userinfo` | software exists that reads only the ID token. It goes to the program directly, never through the browser |
| `scope-profile` | `profile` gives the name and nothing else | idp knows no birthday, gender or website of people. `preferred_username` is there if an administrator has given one |
| `claims-essential` | the parameter `claims` is ignored | optional, and discovery says that we do not have it |
| `userinfo-post-body` | an access token in a form is refused | optional; the header is enough, and a second place is one more to get wrong |

Skipped is what idp does not offer: `address` and `phone`, request objects, refresh tokens.

**Not covered:** pushed requests, programs with a key, and that PKCE is required. The plans here are older than
those; the suite tests them only together with FAPI 2.0, which also binds tokens to a key. They are in
our own tests (`webui/tests/api/`).

This is a test and no certification. That would be an application to the foundation, with a fee.
