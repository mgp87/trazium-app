---
title: Runs and execution
description: How a run is scheduled, what its states mean, and what happens when something goes wrong.
---

A run is one execution of one definition, from trigger to a terminal state.

## State is derived

```
pending → running → waiting_approval → completed | failed | cancelled
```

There is no `status` column. The state is a fold over the run's events in
sequence order, which is why recovery, replay and evidence all fall out of the
same mechanism — see [The chain](/concepts/chain/).

| State | Meaning |
| --- | --- |
| `pending` | Claimed but not started |
| `running` | Executing a step |
| `waiting_approval` | Parked for a human decision, holding no concurrency slot |
| `completed` | Reached the end of the graph |
| `failed` | A node errored, or a limit was breached |
| `cancelled` | Stopped cooperatively by a person |

## Scheduling

Work is claimed straight out of Postgres with `SELECT … FOR UPDATE SKIP LOCKED`.
There is no Redis: one stateful dependency means one backup story and one
restore drill.

Fairness is a per-tenant semaphore bounded by your plan's concurrency. A tenant
at its limit stops claiming work; it cannot queue-jump and it cannot starve its
neighbours. A run parked in `waiting_approval` releases its slot entirely, so a
workflow waiting two days on a person costs nothing.

## Recovery

On startup the runtime finds runs whose last event is not terminal and resumes
from the last completed step. There is no reconciliation pass comparing a status
column against reality, because the log is reality.

Where resume is not safe — a node type that cannot be re-executed idempotently —
that is documented per node type rather than assumed.

## Cancellation and pause

Both are cooperative: a control signal checked between steps, and between
agent-loop iterations. The result is a clean stop at the next checkpoint rather
than a kill, and the event carries the actor and the reason.

```bash
trazium runs cancel <run_id> --reason "superseded by rerun"
```

## Replay

From a run's timeline you can relaunch from the exact step that failed, with the
state it had at that point. That state is the fold up to that sequence number,
not a snapshot someone remembered to take.

## When a limit is breached

The run ends with `run.failed { limit_exceeded }` naming the limit and the value
— not a generic crash. A limit that fails opaquely is indistinguishable from a
bug. See [Limits](/operate/limits/).
