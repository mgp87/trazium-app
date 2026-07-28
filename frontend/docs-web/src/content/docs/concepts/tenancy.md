---
title: Tenancy and access
description: Isolation below the application, token scopes, and what an auditor can and cannot do.
---

## Isolation is enforced by the database

Every data table carries `tenant_id` with a row-level security policy:

```sql
tenant_id = current_setting('app.tenant_id')
```

API middleware issues `SET LOCAL app.tenant_id` per request. The CLI, the
application and webhooks all pass through that same middleware.

The consequence worth stating plainly: an application bug is not a data breach.
Isolation does not depend on every query remembering a `WHERE` clause.

## Scopes

| Scope | Grants |
| --- | --- |
| `read` | List and read runs, events, definitions, refs, secret metadata |
| `write` | Push definitions, create secrets, act on approvals |
| `deploy` | Move refs between environments |
| `admin` | Manage members and tokens |

Scopes compose: a CI token that pushes and promotes needs `write` and `deploy`,
and nothing else.

## Roles

| Role | Scopes |
| --- | --- |
| Owner | All, plus billing |
| Admin | `read`, `write`, `deploy`, `admin` |
| Developer | `read`, `write`, `deploy` |
| Auditor | `read` |

An auditor can read every record and change none of them. That role is the
reason plans are not priced per seat: adding the person who checks your evidence
should never be a cost decision.

## Tokens

Token values are shown once, at creation; only an argon2 hash is stored. There
is no recovery path — issue a new one and revoke the old.

:::note[Planned]
Full RBAC with custom roles, OIDC single sign-on against Entra, Google or Okta,
and an audit trail of control-plane actions (who invited whom, who issued which
token, who changed a limit) are phase-three work.
:::
