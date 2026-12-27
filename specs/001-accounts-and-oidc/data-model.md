# Data model, phase 1

All tables have `tenant_id` as the first part of the primary key and of every foreign key, and forced row level security, except
`tenants`, `tenant_hosts` and `installation`. Times are `timestamptz`, ids uuid v7. *sealed* = AES-256-GCM with key id, bound to tenant, table, row and
column. *hash* = SHA-256 of a random value of at least 128 bits.

| Table | Columns besides `tenant_id` | Rules |
|---|---|---|
| `tenants` | `id`, `name`, `created_at`, `journaled` (up to which entry the journal has the log), `open_sign_up`, `least_strength`, `state` | without tenant |
| `tenant_hosts` | `host`, `internal` | without row level security: it says which tenant a request is for. The host is the key, so it is one thing only; one public and one internal per tenant |
| `installation` | `proof` *sealed*, `epoch`, `sign_in_open`, `ca_cert`, `ca_key` *sealed* | one row, without tenant; `proof` shows at the start whether the sealing key fits |
| `accounts` | `id`, `version`, `state`, `username`, `name`, `password` *sealed*, `password_set_at`, `failures_in_a_row`, `app_seed` *sealed*, `app_added_at`, `app_step`, `recovery` *sealed*, `is_admin`, `created_at`, `leaving_since`, `reset_at`, `reset_to` (what an admin planned, and the address that stays then) | the password rests when `failures_in_a_row` is over 100; `username` unique without case. A step of the app counts once. `recovery` is the hashes of the codes that are left: 80 bits each, and sealed, so the dump alone cannot be tried |
| `addresses` | `id`, `account_id`, `email`, `confirmed_at`, `is_primary`, `recovery_until` | unique (`tenant_id`, `email`); every one is confirmed; one primary per account. With `recovery_until` it is removed and opens only the way back |
| `passkeys` | `id`, `account_id`, `credential_id`, `credential`, `name`, `created_at`, `last_used_at` | `credential_id` unique |
| `upstreams` | `id`, `issuer`, `client_id`, `client_secret` *sealed* | issuer unique; the names come from `IDP_UPSTREAMS` |
| `upstream_links` | `id`, `upstream_id`, `subject`, `account_id`, `shown`, `created_at` | upstream and subject unique |
| `usernames` | `username`, `account_id` | every name somebody has or had; never given to somebody else, not even after purging, so there is no foreign key |
| `groups`, `group_members` | `id`, `name`; `group_id`, `account_id` | name unique without case |
| `invitations`, `invitation_groups` | `id`, `token` *hash*, `email`, `created_by`, `created_at`, `expires_at`; `invitation_id`, `group_id` | 14 days; one per address; deleted when the account is made |
| `mail_codes` | `id`, `purpose`, `account_id`, `email`, `code` *sealed* or `link` *hash*, `tries`, `network`, `created_at`, `expires_at` | 8 digits typed in: 10 min, 5 tries; links: random token, 1 hour, from the machine 15 min (`purpose` `emergency`). The rows are also the count of mails per address and network: what was not used stays for an hour |
| `mails` | `id`, `letter` *sealed*, `tries`, `next_at`, `expires_at` | the outbox; deleted when the mail server took it |
| `attempts` | `id`, `browser` *hash*, `password_of`, `password_at`, `challenge_for`, `challenge`, `act` *hash* (the one act a touch is for), `act_proved`, `expires_at`, `password_link` (the first step came by this link) | the aggregate `Attempt`; 15 min. No foreign key to the account: it is looked up again |
| `sessions` | `id`, `account_id`, `token` *hash*, `created_at`, `used_at`, `expires_at`, `signed_in_at`, `strength`, `methods`, `browser`, `address` | `used_at` written at most once a minute; deleted when it ends, the audit log remembers it |
| `known_browsers` | `account_id`, `browser` *hash*, `first_seen`, `failures_in_a_row` | for the mail on new browsers, and a count of their own |
| `failures` | `id`, `who` *hash*, `network`, `at` | wrong passwords and codes; `who` is account and network, or account and browser if the account knows it; `network` is the address (IPv6: /64); cleaned after an hour |
| `clients` | `id` (text), `version`, `name`, `redirects`, `after_logout`, `everybody`, `algorithm`, `proof` (`nothing`, `secret`, `key`), `pkce_optional`, `created_at`, `backchannel_logout`; with phase 2 `kind` | addresses are a list of exact texts |
| `client_secrets` | `client_id`, `id`, `hash` *hash* or `key` (public, JWK), `created_at` | at most two |
| `client_access`, `client_groups` | `client_id`, `account_id`; `client_id`, `group_id` | whoever loses the last way in loses the service sessions: trigger `end_lost_access` |
| `requests` | `reference` *hash*, `client_id`, `params`, `pushed`, `expires_at`, `opened_at`, `browser` *hash*, `used_at` | pushed ones, and those that wait for a sign-in; 90 s to open, then 15 min for the browser that opened it first; `used_at` when the code is made |
| `service_sessions` | `id` (the `sid`), `session_id` (may be empty from phase 3 on), `account_id`, `client_id`, `live`, `acr`, `amr`, `signed_in_at`, `created_at`, `expires_at` | not `live`: offered, the code is not redeemed yet. Deleted when it ends, with the session, the account or the program by foreign key |
| `codes` | `code` *hash*, `sid`, `redirect`, `challenge`, `nonce`, `scopes`, `expires_at`, `used_at` | 60 s; kept an hour after use, to notice a second use |
| `access_tokens` | `token` *hash*, `sid`, `scopes`, `expires_at`; with phase 2 `purpose` | 10 min |
| `seen_assertions` | `assertion` *hash* of program and `jti`, `expires_at` | what a program signed counts once |
| `logouts` | `sid`, `account_id`, `client_id`, `address`, `algorithm`, `tries`, `next_at` | outbox for back-channel logout, filled by the trigger `tell_program` on `service_sessions`; address and algorithm are copies, because the program may be gone; deleted when it was told |
| `signing_keys` | `id`, `algorithm`, `public`, `private` *sealed*, `state` (`next`, `active`, `old`), `changes_at`; with phase 2 `purpose` | one `next` and one `active` per algorithm |
| `audit` | `number`, `at`, `actor`, `actor_kind`, `client_id`, `address`, `action`, `object`, `before`, `after` | insert only (trigger); people as ids; `before` and `after` for settings, roles and addresses of programs, never for names, e-mail addresses or secrets |
| `audit_seals` | `up_to`, `at`, `hash`, `copied_at` | each minute, copied off the machine with the entries |

```mermaid
erDiagram
    TENANT ||--o{ ACCOUNT : has
    TENANT ||--o{ CLIENT : has
    ACCOUNT ||--o{ ADDRESS : has
    ACCOUNT ||--o{ PASSKEY : has
    ACCOUNT ||--o{ UPSTREAM_LINK : has
    ACCOUNT ||--o{ SESSION : "signs in"
    SESSION |o--o{ SERVICE_SESSION : opens
    CLIENT ||--o{ SERVICE_SESSION : for
    SERVICE_SESSION ||--o| CODE : "is redeemed by"
    CLIENT ||--o{ CLIENT_ACCESS : allows
```

Later phases add: `streams`, `events` (002); `offers`, `connections`, `clients.typing_passwords`, `accounts.only_here` (003); `manifests`, `assignments`,
`policies`, `bundles` (004); `outpost_hosts` (005); `service_accounts`, `keys` (006).
