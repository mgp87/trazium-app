# Runbook

What to do when something has gone wrong, written for somebody who has not done
it before and is doing it at three in the morning.

Every procedure here has been run. The restore has been timed. If you change
one, run it again and change the timing.

---

## 1 · Is it us?

```bash
curl -sS https://api.trazium.com/v1/health     # the process is up
curl -sS https://api.trazium.com/v1/ready      # and the database answers
```

`ready` failing while `health` passes means Postgres. Everything else means the
process or what is in front of it.

Sentry has the errors, tagged with `org` and `request_id`. A report there names
the tenant and the run, so the next click is the timeline of the thing that
broke rather than a question to the customer.

```bash
# What this deployment has answered since it started
curl -sS -H "authorization: Bearer $TOKEN" https://api.trazium.com/v1/metrics
```

`trazium_server_errors_total` climbing is the number worth paging on.
`trazium_refusals_total` climbing is usually somebody's expired token and not an
incident.

## 2 · Runs are not starting

In order of likelihood:

**The tenant is at its concurrency limit.** Runs sit in `pending`, which is what
queued means here. `GET /v1/usage/slots` says how many are running and how many
are allowed.

**The tenant is past its monthly allowance.** New runs answer 402 with the
numbers; runs already going are unaffected by design. Check `plan` in
`GET /v1/usage`.

**No worker is claiming.** The API process runs the workers; if it is up and
runs still sit in `pending` with slots free, look for `could not claim work` in
the logs.

**A stale claim.** A worker that died holding a claim releases it after five
minutes, automatically, at startup and on a timer. If a run is stuck longer than
that, the reaper is not running.

## 3 · A customer says a chain does not verify

Take it seriously and do not reassure them before checking.

```bash
trazium verify <run-id>
```

The report names the exact `seq` where the chain stops adding up. Then:

- **`chain.walk` fails at a seq** — an event was changed or removed below the
  application. The app role holds no `UPDATE` or `DELETE` on `events`, so this
  means database access outside the application: a migration run by hand, a
  restore from a bad backup, or somebody with the owner credentials.
- **`payload.hashes` fails** — the event is intact and the payload it points at
  is not. Check the object store for that hash.
- **Neither fails but the customer disagrees** — they are comparing against an
  export taken before a replay. A replay makes a new run; the old one is
  unchanged and both verify.

Retention never causes this. It takes whole runs, so a run that expired is gone
entirely rather than partially — and `retention.applied` in the organisation's
chain says when and how many.

## 4 · Backups

Taken by `ops/backup.sh`, encrypted with `age` before they leave the machine,
kept 30 days.

Server-side encryption is not enough on its own: it protects against somebody
stealing a disk, not against somebody holding the bucket's credentials. A dump
of this database is every customer's chain.

```bash
# What exists
aws s3 ls s3://trazium-backups/ --endpoint-url "$BACKUP_S3_ENDPOINT"
```

The script refuses to upload a dump under 10 KB — that is the size of an empty
database, and the way a misconfigured `DATABASE_URL` quietly replaces thirty
days of good backups with thirty days of nothing.

## 5 · Restoring

**Never into the live database by default.** Restore into a fresh one and switch
over: a restore that turns out to be wrong is recoverable, a restore over live
data is not. The script refuses a URL that looks live unless `I_MEAN_IT=yes`.

```bash
export RESTORE_URL="postgres://…/trazium_restored"
export BACKUP_BUCKET="s3://trazium-backups"
export BACKUP_AGE_KEY_FILE=~/.trazium/backup.key
ops/restore.sh                                    # newest
BACKUP_FILE=trazium-2026-08-30T02-00-00Z.dump.age ops/restore.sh   # a specific one
```

It decrypts, loads in parallel, and then checks four things that "it loaded
without error" does not cover: every run has its chain head, no chain has a gap,
RLS is still forced on every tenant table, and the app role still cannot delete
an event.

**Measured:** a database of 1 organisation, 1 run and 13 events restores and
checks in **under a second**. That number is here to be replaced with a real
one — re-run the rehearsal against a production-sized dump and write down what
it says. The DoD is under an hour; the rehearsal is how you know.

## 6 · Proving a restore worked

The checks in step 5 are structural. The arithmetic is checked by the product:

```bash
TRAZIUM_API=http://localhost:8080 trazium verify <run-id>
```

Point an API process at the restored database, pick a handful of runs across
different months, and verify each. A restore where the chains still walk is a
restore that kept the evidence, which is the only definition that matters here.

## 7 · Rehearsing, on a Tuesday afternoon

```bash
SOURCE_URL="postgres://…/trazium" \
TARGET_URL="postgres://…/trazium_rehearsal" \
ops/rehearse.sh
```

Same path with the bucket and the encryption taken out, so it runs in CI on
every change. That is deliberate: restores rarely fail on the upload or the
decryption. They fail on a schema that moved, a role that does not exist, or an
extension nobody remembered — and all three break here, on a Tuesday, rather
than at three in the morning.

`pg_dump` must be at least the server's major version. The script checks and
says so, because it is the most common way this fails on a laptop.

## 8 · Turning something off

- **One tenant, temporarily** — set `runs_per_month` to what they have already
  used. New runs are refused with a sentence that says why; runs in flight
  finish. Nothing is deleted.
- **Everything, briefly** — stop the API process. Runs in flight stop at their
  next step boundary and resume from the log when it comes back; the queue holds
  what was waiting. This is the shape every failure here takes, which is why the
  engine reads its own log rather than trusting anything it remembered.
- **A single run** — `POST /v1/runs/{id}/cancel`, which asks rather than kills.
  It stops at a step boundary, never halfway through something.

---

## What is not here yet

- **Restore timing against a production-sized database.** The rehearsal proves
  the path; nobody has yet dumped a hundred gigabytes and timed it. Do that
  before the number in step 5 is quoted to anybody.
- **A tested failover.** There is one database. Losing it means restoring from
  a backup, and that is the whole plan.
- **Payload store recovery.** Objects live in R2 with versioning; that has not
  been rehearsed and should be, because a chain that verifies against payloads
  nobody can fetch is only half the evidence.
