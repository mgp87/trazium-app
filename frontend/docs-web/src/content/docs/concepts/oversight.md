---
title: Human oversight
description: The EU AI Act Article 14 taxonomy, recorded as events rather than as an audit-log side effect.
---

The Regulation asks for evidence that a person could supervise the system, and
did. Trazium records oversight as first-class events, not as a log line written
beside the real work.

## The three modes

| Mode | What it means | Node |
| --- | --- | --- |
| Human in the loop | The run stops and waits for a decision | `approval` |
| Human on the loop | The run proceeds while a person can intervene | `oversight.hotl` |
| Human in command | A named person holds authority to override or stop | `oversight.hic` |

A run parked for approval holds no concurrency slot. A workflow waiting on a
person for two days costs nothing.

## Every transition carries an actor and a reason

Cancellation and pause are cooperative: a control signal checked between steps,
and between agent-loop iterations, producing a clean stop at the next
checkpoint rather than a kill. The event records who asked and why.

```json
{
  "seq": 144,
  "event_type": "approval.granted",
  "step": "approve",
  "actor": "user:d.okoye",
  "reason": "Transcript reviewed; outcome consistent with the role brief.",
  "payload_hash": "5ad9…c410",
  "prev_hash": "a19c…0517"
}
```

Human oversight is only evidence if changing it is detectable. That is what the
chain is for.

## Kill switch

:::note[Planned]
The hierarchical kill switch is a phase-2 surface.
:::

The kill switch is hierarchical — workflow, environment or whole organisation —
draining the queue and blocking new launches until an explicit two-step re-arm
with a mandatory reason.

## Transparency and the risk register

`oversight.transparency` records that a person was told they were dealing with
an AI system (Article 50). `oversight.risk_log` writes a risk, mitigation,
incident or substantial modification into the register (Articles 9 and 12).

For the full article-by-article map, see the
[EU AI Act evidence checklist](https://trazium.ai/eu-ai-act-checklist).
