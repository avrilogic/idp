# Feature Specification: Tenants for others

**Created**: 2026-12-24 · **Status**: short · **Needs**: 001; built when there is a second tenant

The separation itself is built in phase 1. This phase makes it usable for somebody who is not Jean. Background:
[accounts](../../docu/accounts.md#tenants).

## User Stories

1. **(P1)** Jean, as operator, creates a tenant with a host name and invites its first admin. **Accepted when** that admin sees an empty idp under their own
   name and nothing of the first tenant.
2. **(P1)** The tenant admin does everything an admin does today, for their tenant only. **Accepted when** the API tests of phase 1 pass with the second
   tenant, and each fails with ids of the first.
3. **(P2)** An operator cannot see people of a tenant until its admin lets them in for a limited time, visible in its log.
4. **(P2)** Tenant B accepts people of tenant A as an upstream provider. **Accepted when** ending the account in A ends the session in B.
5. **(P3)** A tenant is exported and deleted.

## Requirements

| | Requirement |
|---|---|
| FR-601 | Role operator, separate from tenant admin; only accounts of the first tenant can have it; needs a passkey |
| FR-602 | A host name belongs to one tenant; proven by a DNS record before it is used; its certificate comes from the proxy |
| FR-603 | Limits per tenant: people, services, sign-ins per minute, mails per hour. One tenant cannot use up the hashing places of all |
| FR-604 | Sender address and look (name, logo, theme) per tenant; no foreign scripts or styles |
| FR-605 | Suspending a tenant stops sign-ins and streams; deleting it waits 30 days |
| FR-606 | Moving a tenant to its own installation: export with everything but signing keys; the other side makes new ones |
| FR-607 | Before the first tenant of a stranger: privacy text, contract for processing data, deletion periods. Jean decides whether that is wanted at all |
