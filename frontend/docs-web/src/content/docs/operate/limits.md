---
title: Limits and quotas
description: The bounds a run executes under, and what happens at the edge.
---

Per-run limits exist so no single run can degrade the platform for everyone
else. They are tiered by plan.

| Limit | Default | Breach behaviour |
| --- | --- | --- |
| Wall clock per run | 30 min | `run.failed { limit_exceeded }` |
| Payload per step | 10 MB | `run.failed { limit_exceeded }` |
| Steps per run | 500 | `run.failed { limit_exceeded }` |
| Concurrent runs | per plan | The run waits; it does not fail |
| Runs per month | per plan | New runs are refused with `429` |
| Evidence retention | per plan | Partition dropped at expiry |

## Breaches are explained, not crashed

```json
{
  "event_type": "run.failed",
  "reason": "limit_exceeded",
  "limit": "max_step_payload_mb",
  "value": 11.4
}
```

The event names the limit and the value. A limit that fails opaquely is
indistinguishable from a bug, and the support conversation costs more than the
limit saved.

## Sandbox limits

`code.custom` runs under its own bounds, independent of the run limits:

| Bound | Default |
| --- | --- |
| CPU interrupt | ~2 s |
| Memory | 128 MB |
| Wall clock | 30 s |
| Network | none |
| Filesystem | none |

`while (true) {}` fails that run cleanly and touches nothing else.

## Agent bounds

An agent node is bounded twice: by `max_iterations` and by a currency budget.
Whichever is reached first ends the loop, and the reason is recorded.

## Concurrency is fair, not first-come

A per-tenant semaphore bounded by your plan means one tenant cannot consume
another's capacity. A run parked in `waiting_approval` releases its slot
entirely.

## Payload storage

Payloads above the inline threshold go to content-addressed object storage and
are fetched on demand through signed URLs. Content addressing gives
deduplication for free — the same document attached to a hundred runs is stored
once.
