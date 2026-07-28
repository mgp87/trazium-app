---
title: EU AI Act mapping
description: Which obligation each capability addresses, and which are still ahead.
---

:::caution[Status]
The Rust core is in development. Pages and sections marked **Planned** are
specified but not yet shippable.
:::

Trazium does not make you compliant. It produces the record a compliance case is
built on. Deciding which obligations apply to your system, and whether your
evidence satisfies them, remains yours.

## Article by article

| Article | Obligation, in short | In Trazium | Status |
| --- | --- | --- | --- |
| **9** | Risk management as a continuous, recorded process | Risk register per workflow, written into the chain | Planned |
| **12** | Automatic recording of events over the system's lifetime | The append-only hash chain — this is the core mechanism | Available |
| **14** | Human oversight: in the loop, on the loop, in command | Approval nodes, live intervention, named authority, kill switch | Partly available |
| **15** | Accuracy, robustness and cybersecurity, demonstrably | Continuous evals with drift alerts; sandboxing and per-run limits | Partly available |
| **26** | Deployer obligations, including keeping the logs | Retention windows and evidence export | Partly available |
| **27** | Fundamental rights impact assessment | FRIA generator, pre-filled from the real system | Planned |
| **50** | Transparency: telling people they are dealing with AI | Disclosure node that records the notice and the acknowledgement | Planned |
| **72** | Post-market monitoring | Scheduled evals, alerting and operational metrics | Planned |
| **73** | Serious incident reporting | Incident record with linked runs, deadlines and a draft notification | Planned |
| **86** | Right to an explanation of an individual decision | Explainability report per run | Planned |
| **Annex IV** | Technical documentation | Generated from definitions, versions, evals and run statistics | Planned |

## What Article 12 actually asks of a running system

It requires that high-risk systems technically allow automatic recording of
events over their lifetime, sufficient to identify risks and substantial
modifications, and that records are reliable and demonstrably complete.

Three properties follow, and they are engineering properties, not policy ones:

1. **Recording cannot be optional at runtime.** If a code path can skip the log,
   the log is a sample.
2. **Records cannot be editable after the fact.** The application role holds no
   `UPDATE` and no `DELETE`, and that grant is tested rather than assumed.
3. **Completeness has to be demonstrable.** A hash chain makes a gap detectable
   rather than arguable — `verify` names the sequence number.

## The oversight taxonomy

Article 14 is not one control, it is three, and Trazium records them as
different events:

| Mode | The system… | Node |
| --- | --- | --- |
| In the loop | stops and waits for a decision | `approval` |
| On the loop | proceeds while a person can intervene | `oversight.hotl` |
| In command | names who may override or stop it | `oversight.hic` |

Human oversight is only evidence if altering it is detectable. That is what the
chain is for.

## Timeline

Transparency obligations and GPAI enforcement powers apply from August 2026;
high-risk obligations later. The useful reading is not "there is time" but
"every run executed without evidence between now and then is permanently
undocumented" — evidence capability cannot be retrofitted the quarter before an
audit.

For the full engineering checklist, see the
[EU AI Act evidence checklist](https://trazium.ai/eu-ai-act-checklist).
