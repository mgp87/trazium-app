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

## Who answers for the system

Supervision says a human was in the loop. Accountability says which human
answers for the system itself — and the two are not the same record. A
committee cannot be called before a regulator, cannot explain a decision to a
court, and dissolves into diluted responsibility at the moment it was formed
for. What the chain can prove is a name.

What exists today is the actor on every decision: an approval, a denial, a
cancellation and a promotion each carry the person who did it and the reason
they gave. There are no anonymous decisions in the chain.

:::note[Planned]
Named accountability per definition and environment is an M17 surface. Nothing
below is shippable yet; it is specified so you can build against it.
:::

The planned model adds four things, each an ordinary definition — YAML, canon,
hash — so none of it is a second source of truth:

- **`accountable`** — one named person answerable for a definition in an
  environment, with a validity window and delegation that expires. The `raci`
  block is canonicalised with the definition, so changing who answers changes
  `def_hash`. Accountability cannot be assigned to a group, a mailbox or a
  vacant role; that is the failure this is built against, not an edge case.
- **A signature gate on promotion** — a high-risk definition reaches production
  only after its impact assessment is signed against that exact `def_hash`. The
  signature event precedes the promotion event in the same chain, and `verify`
  checks that order. Signing after the fact is not restricted; it is
  impossible, and the attempt is recorded.
- **`veto_authority`** — who may pull the kill switch, at which scope, with a
  named alternate. Checked before the switch fires and written into the stop
  event, so a stop names the person and the authority they held at that moment.
- **A convergent control catalogue** — one control mapped onto the AI Act,
  ISO/IEC 42001, GDPR, NIS2 and DORA at once, with coverage computed from the
  log rather than declared in a checkbox. A single human approval event is
  evidence for several regimes without being recorded several times.

Trazium is not certified and certifies nobody. It produces the evidence that
the controls actually ran, which is the part that cannot be assembled the week
before an audit.

For the full article-by-article map, see the
[EU AI Act evidence checklist](https://trazium.ai/eu-ai-act-checklist).
