# Updates and vulnerabilities

```mermaid
flowchart LR
    N[audit.yml<br/>every night] -- finds something --> I[Issue in this repo]
    R[Renovate] -- security at once,<br/>the rest on Mondays --> P[Pull request]
    I & P --> A[Agent with the skill<br/>deps-update]
    A -- checks, short report --> J[a person merges]
    J --> D[Image, rollout]
```

| | Finds | Where |
|---|---|---|
| `node scripts/deps.mjs audit` | known vulnerabilities, indirect packages too, and the standard library | `audit.yml` every night and on every change of a lock file; by hand |
| `node scripts/deps.mjs outdated` | direct dependencies that are not the newest, also new major versions | by hand |
| Renovate | new versions, as pull requests | `renovate.json`; Renovate itself runs elsewhere. Without it: `outdated` by hand |

The nightly run keeps one issue, "Known vulnerabilities in dependencies". It
opens it, updates it and closes it once everything is clean. In a public repository the issue is public, too. It says nothing that anybody could not find out
from the lock files, but it is one more reason to repair it on the same day.

Renovate compares with the OSV database only for direct packages. That is why
the nightly check exists as well.

A person merges, not a machine. Nothing is rolled out by a merge: a new version is
built, signed and installed [by hand](deployment.md#a-new-version).

## When something is found

Tell Claude Code: "fix the vulnerabilities". The skill
`.claude/skills/deps-update` knows the way from the finding to a tested
change. What cannot be updated yet is written down in
[versions.md](versions.md).
