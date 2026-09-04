# API reference

`https://api.trazium.com/v1`

Everything the application does, it does through here. There is no privileged
internal route — the browser holds a session and the CLI holds a key, and both
arrive at the same endpoints under the same rules.

<!-- routes:begin — every path below is checked against the router by crates/api/tests/docs.rs -->

## Authenticating

Two planes, told apart by the shape of what you present. There is no falling
back from one to the other: a request's identity must not depend on which
attempt happened to succeed.

```http
authorization: Bearer trz_api_9f3a_…      # an API key
authorization: Bearer eyJhbGciOi…          # a WorkOS session token
```

**Scopes** on a key: `read`, `write`, `deploy`, `admin`. **Roles** on a
person: `owner`, `admin`, `developer`, `auditor`. Each endpoint below names
what it needs.

An API key cannot reach `/v1/tokens` — issuing credentials is a person's act.

### Refusals

| Status | Code | Means |
|---|---|---|
| 401 | `unauthenticated` | No credential, or not one we issued. |
| 403 | `forbidden` | Valid, but this scope may not. |
| 403 | `not_owner` | This is an owner's act, and a key is not a person. |
| 403 | `no_organisation` | Signed in, belonging to nothing. |
| 403 | `wrong_credential` | The other plane's door. |
| 404 | `not_found` | Absent, or another tenant's — the same answer either way. |
| 402 | `quota_exceeded` | The plan's monthly allowance is spent. Different from a rate limit: one clears in a minute, the other needs somebody to decide something. |
| 429 | `rate_limited` | Too many, too fast. |

Errors are `{"code": "...", "message": "..."}`, and the message is written for
a person to read.

---

## Runs

| | | |
|---|---|---|
| `GET` | `/v1/runs` | `read` — `?workflow=`, `?env=`, `?state=`, `?parent=`, `?project=`, `?q=` (run id or workflow name), `?from=`/`?to=` (instants over `startedAt`), `?limit=` (max 500). Newest first. |
| `POST` | `/v1/runs` | `write` — start one. Returns **202** as soon as it exists, not when it finishes. |
| `GET` | `/v1/runs/{id}` | `read` |
| `POST` | `/v1/runs/{id}/cancel` | `write` — asks rather than kills; the engine stops at its next checkpoint. Needs a `reason`. |
| `POST` | `/v1/runs/{id}/cassette` | `write` — record this run as a replayable fixture. |
| `GET` | `/v1/cassettes` | `read` — the recordings, optionally by workflow. |
| `GET` | `/v1/runs/{id}/export` | `read` — the chain as JSONL, or `?format=bundle` for the archive with payloads and a manifest. |
| `POST` | `/v1/runs/{id}/pause` | `write` — the same signal, resumable. Needs a `reason`. |
| `POST` | `/v1/runs/{id}/resume` | `write` — continues from exactly where it stopped. |
| `GET` | `/v1/workflows/{slug}/policies` | `read` — which policy is active per environment. |
| `PUT` | `/v1/workflows/{slug}/policies/{env}` | `deploy` — bind a policy, or change it, without touching the workflow. |
| `GET` | `/v1/workflows/{slug}/policies/violations` | `read` — the workflow's recent policy violations. |
| `GET` | `/v1/killswitch` | `read` — what is stopped, and everything that ever was. |
| `POST` | `/v1/killswitch` | `admin` — stop an org, an environment or a workflow. Needs a `reason`. |
| `POST` | `/v1/killswitch/{id}/disarm` | `admin` — release it, in two steps. |
| `GET` | `/v1/boundaries` | `read` — actions nothing takes on its own. |
| `POST` | `/v1/boundaries` | `admin` — draw a line no workflow can lower. |
| `DELETE` | `/v1/boundaries/{id}` | `admin` — a decision with a date, not a delete. |
| `POST` | `/v1/runs/{id}/replay` | `write` — `{"fromSeq": 87}`. A new run that carries what it does not re-execute. |
| `GET` | `/v1/runs/{id}/events` | `read` — the chain, `?after=` `?limit=` |
| `POST` | `/v1/runs/{id}/verify` | `read` — walks the chain. `exitCode` 0 or 1. |
| `GET` | `/v1/logs` | `read` — events across every run. `?q=` `?workflow=` `?env=` `?type=` `?divergedOnly=` `?before=` |
| `GET` | `/v1/payloads/{hash}` | `read` — a payload too big to travel with its event. |

```bash
curl -X POST $API/v1/runs -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"workflow": "screening", "env": "prod", "input": {"decision": "advance"}}'
```

Paginate events by `seq` and logs by the opaque `nextBefore` cursor. Both grow
at the head, so an offset would walk backwards while you read it.

## Workflows

A workflow is the named container a version belongs to: the name people say
out loud, what a ref points at, what a run reports against. It is created by
the push — a definition carries a `name`, and its slug is that name — so there
is no call to make before the first `POST /v1/definitions`. `POST` here is for
somebody starting on an empty canvas rather than from a file.

| | | |
|---|---|---|
| `GET` | `/v1/workflows` | `read` — `?project=` narrows to one project. |
| `POST` | `/v1/workflows` | `write` — `{"name", "description", "trigger", "project", "draft"}`. `409` when the slug is taken. |
| `GET` | `/v1/workflows/{slug}` | `read` |
| `GET` | `/v1/workflows/{slug}/draft` | `read` — the editor's working copy. `404` when nothing is saved. |
| `PUT` | `/v1/workflows/{slug}/draft` | `write` — saves without promoting anything; returns the new `revision`. |

The draft is the one mutable thing in this product: nothing is hashed, nothing
is versioned, no event is written. It becomes a version when it is pushed.

## Projects

A project is the unit of ownership: workflows file under one, people are
granted a role in one. The grant narrows and never widens — the organisation
role still bounds what somebody may do. The slug is identity and never follows
a rename: it is in bookmarks, in links an auditor filed, and in the scope the
application remembers between visits.

| | | |
|---|---|---|
| `GET` | `/v1/projects` | `read` |
| `POST` | `/v1/projects` | `admin` — `{"name", "description", "tag", "members", "ownerId"}`. `409` when the slug is taken. |
| `PATCH` | `/v1/projects/{id}` | `admin` — label, owner, and `workflows` as the whole set. |
| `DELETE` | `/v1/projects/{id}` | `admin` — the workflows survive; they stop being filed. |
| `PUT` | `/v1/projects/{id}/members` | `admin` — the grants, as the whole set. An owner who is no longer a member stops being the owner. |

## Definitions and refs

| | | |
|---|---|---|
| `GET` | `/v1/definitions` | `read` |
| `POST` | `/v1/definitions` | `deploy` — YAML or JSON. Idempotent by content: the same file is the same version. |
| `GET` | `/v1/definitions/{hash}` | `read` |
| `GET` | `/v1/refs` | `read` — every pointer. |
| `GET` | `/v1/workflows/{slug}/refs` | `read` — including the empty environments. |
| `PUT` | `/v1/workflows/{slug}/refs/{env}` | `deploy` — `{"defHash": "…"}`. Moves the pointer, writes the event. |
| `GET` | `/v1/environments` | `read` — the organisation's ordered pipeline. |
| `POST` | `/v1/environments` | `admin` — `{"name", "kind", "description", "afterRank"}`. Ranks are an order: everything after the insertion point shifts up and the pipeline is renumbered from zero. |
| `GET` | `/v1/schema/workflow-v1.json` | public — the JSON Schema, for editors. |
| `GET` | `/v1/openapi.yaml` | public — the OpenAPI 3.1 contract, for whatever generates a client. |

```bash
curl -X POST $API/v1/definitions -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/yaml' --data-binary @screening.yaml
```

Promotion is refused when the definition names a secret the target environment
does not have, and says which one.

## Triggers

| | | |
|---|---|---|
| `POST` | `/v1/hooks/{token}` | public — the door. The URL is the credential; an HMAC signature over the body is checked when the hook has a secret. |
| `GET` | `/v1/workflows/{slug}/hooks` | `read` |
| `PUT` | `/v1/workflows/{slug}/hooks/{env}` | `deploy` — create or rotate. |
| `DELETE` | `/v1/workflows/{slug}/hooks/{env}` | `deploy` |
| `GET` | `/v1/workflows/{slug}/schedule` | `read` |
| `GET` | `/v1/schedules` | `read` — `?project=`. Every cron entry in the organisation. |
| `PATCH` | `/v1/schedules/{id}` | `deploy` — `{"enabled": false}`. Pause a timetable entry, or let it run again. |

One token per workflow **and** environment: staging must not be able to fire
production, and rotating one must not silently disable the other.

A schedule is not authored. It is reconciled from what each environment points
at: a promoted definition with a `trigger.cron` node has one, and a definition
that loses the node stops having one within the minute. Timing is part of the
version, which is why promoting a definition promotes its timing too — and why
nothing here creates a schedule. `enabled` is the exception, and the only
operational fact about a schedule: reconciling leaves it alone, so an entry
paused at 3am stays paused through the next deploy.

## Alerts

A rule is a metric, a window, a line and somewhere to say so. The evaluator
runs on the same tick as the scheduler; every figure it compares is counted
from rows somebody can go and look at.

| | | |
|---|---|---|
| `GET` | `/v1/alerts/rules` | `read` — `?project=` narrows to rules naming its workflows, and keeps every org-wide rule. |
| `POST` | `/v1/alerts/rules` | `admin` — `{"name", "metric", "threshold", "windowMinutes", "workflows", "environments", "channel", "target"}`. |
| `PATCH` | `/v1/alerts/rules/{id}` | `admin` — retune it, or silence it. |
| `DELETE` | `/v1/alerts/rules/{id}` | `admin` — the firings it produced survive it. |
| `GET` | `/v1/alerts/events` | `read` — what fired, newest first. |
| `POST` | `/v1/alerts/events/{id}/ack` | `write` — somebody has this. Not a delete: the firing stays, with who picked it up beside it. |
| `POST` | `/v1/alerts/events/ack` | `write` — everything currently unread, in one call. |
| `DELETE` | `/v1/alerts/events/{id}` | `write` — remove one from the list. |
| `DELETE` | `/v1/alerts/events` | `write` — clear the list. The rules are untouched, and `alert.fired` stays in the chain. |

Metrics: `failure_rate` (percent of runs in the window), `divergences`,
`run_duration_p95` (ms), `queue_depth` and `approvals_waiting` — the last two
about now rather than about the window. Channels: `email`, `slack`, `webhook`.

**The window is the throttle.** A metric over fifteen minutes stays over the
line for fifteen minutes, so a rule that fired does not fire again until its
window has passed. Delivery is best effort and never retried: the firing is
already in `alert_events` and in the chain as `alert.fired`, and a retry loop
against a provider having a bad afternoon turns one incident into two.

Every change to a rule is an event in the organisation's chain —
`alert.rule.created`, `.updated`, `.deleted` — naming the actor and, for an
update, what the rule was before. An alert nobody hears is indistinguishable
from one that never fired, so who silenced it is not a row somebody could edit.

There is no `spend` metric, though the schema's enum has one. Nothing here
knows what a model costs until billing brings a price list with an effective
date, and a rule about money would be one that never fires — a silence
indistinguishable from everything being fine.

## Approvals

| | | |
|---|---|---|
| `GET` | `/v1/approvals` | `read` — what is waiting, oldest first. |
| `POST` | `/v1/approvals/{run}/{seq}` | `write`, **or** a one-approval token from an email link. `{"decision": "granted", "comment": "…"}` |

## Secrets and credentials

| | | |
|---|---|---|
| `GET` | `/v1/secrets` | `read` — names and dates, never values. |
| `PUT` | `/v1/secrets/{name}` | `admin` — set or rotate. |
| `DELETE` | `/v1/secrets/{name}` | `admin` |
| `GET` | `/v1/credentials` | `read` |
| `POST` | `/v1/credentials` | `admin` — a provider key, validated against the provider unless you say otherwise. |
| `DELETE` | `/v1/credentials/{name}` | `admin` |

A value goes in and never comes out. Reading is by name, date and last four
characters — enough to tell two keys apart, not enough to use one.

## Organisation

| | | |
|---|---|---|
| `GET` | `/v1/me` | any — who is asking, and where. The smoke test, and the only endpoint both planes answer for. |
| `PATCH` | `/v1/org` | `admin` — rename. The slug does not follow: it is in bookmarks and issued tokens. |
| `GET` | `/v1/members` | `read` — a list only an owner could open is a list nobody checks. |
| `PATCH` | `/v1/members/{id}` | `admin` — `{"role": "developer"}` |
| `DELETE` | `/v1/members/{id}` | `admin` — ends the membership, not the person. |
| `GET` | `/v1/tokens` | session only |
| `POST` | `/v1/tokens` | session only — the secret exists in this one response and nowhere else. |
| `DELETE` | `/v1/tokens/{id}` | session only |
| `GET` | `/v1/org/limits` | `read` — what the plan allows, and where this month stands against it. |
| `GET` | `/v1/org/permissions` | `read` — what each role may do, and the scope behind it. |

An organisation always has an owner: the last one cannot be demoted or
removed. Only an owner grants ownership — and an API key holds `admin` without
being anybody, so it cannot.

`/v1/org/permissions` is computed from the function that enforces the rules
rather than stored beside it, so it cannot describe a rule this build does not
apply. It follows that it is read-only: roles become configurable with RBAC,
and until then a control that changed nothing would be worse than a table
somebody can read.

## Usage

| | | |
|---|---|---|
| `GET` | `/v1/usage` | `read` — `?range=24h\|7d\|30d`. Runs, failures, latency, approvals, tokens, models, and the plan's standing. |
| `GET` | `/v1/usage/slots` | `read` — how busy this organisation is and how busy it may be. |
| `GET` | `/v1/overview` | `read` — `?project=`. The figures on the front page, folded from the rows underneath them. |
| `GET` | `/v1/overview/activity` | `read` — `?project=`. Runs per hour over the last day, including the quiet hours. |
| `GET` | `/v1/metrics` | `read` — Prometheus text for whatever scrapes this deployment. Aggregate only, and behind a credential like everything else: a scrape endpoint left open is a public read of how busy a company is. |

No money in it, on `/v1/usage` or on `/v1/overview`. Nothing here knows what a
model costs until billing brings a price list with an effective date, and a
spend column reading `$0.00` for real traffic would be worse than no column —
zero reads as free. The overview reports tokens instead, which is a number
somebody can go and look at.

`plan` carries where this month stands: `runsUsed`, `runsAllowed` (zero means
unmetered), `resetsAt`, `retentionDays`, `concurrency`, and `oldestRun` — a
retention promise means little without the history actually held beside it.

**A quota refuses at the door and never mid-run.** Starting a run past the
month's allowance answers 402 with a sentence saying how far over, out of what,
and when the count resets. A run already going is never stopped for a quota:
that would be an outage with a reason rather than a limit. Warnings land in the
organisation's chain as `quota.warned` at 80% and 95%, once each per month.

## Health

| | | |
|---|---|---|
| `GET` | `/v1/health` | public — the container's healthcheck. |
| `GET` | `/v1/ready` | public — the database answers. |

<!-- routes:end -->

---

## Limits

**600 requests a minute per address** before you are identified, and a
per-credential budget after. The first exists because verifying a key costs an
argon2 hash on purpose, and that cost is paid before anybody knows whether the
key is real.

**2 MiB** request bodies. A run's payloads are bounded separately, per
organisation.

## Notes that save an afternoon

**A run id is a UUID; a `seq` is a position in that run's chain.** Together
they name an event exactly, and that pair is what an approval link, a replay
and a finding all point at.

**Payloads over 32 KiB** are not in their event. The event carries the hash;
`GET /v1/payloads/{hash}` carries the bytes. A client that reads only
`event.payload` sees `null` for exactly the payloads worth reading.

**`verify` is a gate, not a report.** It exits 1 naming the position where the
chain stops adding up, which is what makes it useful in CI.

## Generating a client

The contract is [`packages/openapi.yaml`](../packages/openapi.yaml), OpenAPI
3.1, and a running deployment serves its own copy at `/v1/openapi.yaml` — so a
generator points at the deployment it will actually talk to.

```bash
curl -sS $API/v1/openapi.yaml -o trazium.yaml
npx @openapitools/openapi-generator-cli generate \
  -i trazium.yaml -g typescript-fetch -o ./trazium-client
```

The spec is written rather than derived from annotations, and checked rather
than trusted: `crates/api/tests/docs.rs` fails the build when the router serves
a path the spec omits **or** the spec documents one that no longer exists. A
client generated from a drifted spec is a client that fails at runtime against
endpoints its author never doubted.

See also: **[CLI](cli.md)** — every one of these has a command.
