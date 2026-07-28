---
title: Code nodes
description: How a JavaScript or Python node is authored, analysed, sandboxed and run — and what the chain records at each stage.
---

A code node holds a transform you wrote. It is the most powerful node in the
catalogue and the only one that runs code we have never seen, so its lifecycle
is the one worth understanding in full.

Four stages, in order. Nothing skips a stage.

## 1. You author it against placeholders

The source you write never contains a credential. It references one by name:

```javascript
// code.custom — language: javascript
const res = await http.post('https://api.salesforce.com/services/data/v60.0/sobjects/Lead', {
  headers: { authorization: `Bearer ${secrets.salesforce_token}` },
  body: { Email: input.email, Company: input.company },
})

return { leadId: res.body.id }
```

`secrets.salesforce_token` is a **named credential**: one name, a different
value in every environment. The name is part of the definition and travels with
it; the value is not, and never appears in the YAML, the hash, the diff, or any
event payload.

That is why the same definition hash can run in staging and in production
without editing: what changes is which values the name resolves to.

:::note
A definition referencing a name that has no value in the target environment
cannot be promoted into it. The refusal happens at promotion, not at 3am on the
first run.
:::

## 2. It is saved, and analysed before it can run

`trazium push` sends the definition to the API, which stores it and runs a
static analysis pass over every code node before the definition is accepted.

The analyser parses the source — it does not execute it — and refuses on:

| Finding | Why it is refused |
| --- | --- |
| Dynamic evaluation (`eval`, `new Function`, `exec`, `compile`) | Source that constructs source cannot be analysed, so nothing downstream can be relied on |
| Filesystem or process access | The sandbox denies these anyway; asking for them means the code will fail at runtime, and failing at push is cheaper |
| Network calls outside the provided `http` client | Egress has to pass the allow-list and the audit, which only the provided client does |
| A secret literal — a token, key or password matching a known credential shape | The one class of mistake that cannot be undone once it is in a hash-chained record |
| Unbounded loops with no exit condition reachable from the source | The wall-clock limit would kill it, but at the cost of a run |

The result is recorded, pass or fail:

```
$ trazium push
  analysing 2 code nodes
  ✓ normalise_lead        javascript   no findings
  ✖ enrich_account        python       secret literal at line 14

  refused — 1 finding
```

A refused push writes nothing. An accepted one writes the definition and its
analysis result together, so "what did the analyser say about the code that ran
here" is answerable months later without re-running anything.

:::caution[Static analysis is a gate, not a proof]
It catches the classes above. It does not prove your transform is correct, and
it is not a substitute for the sandbox — which is why the sandbox exists
underneath it. Two mechanisms, because either alone would be a single point of
failure.
:::

## 3. A sandbox is instantiated

When a run reaches a code node, the runtime creates a fresh sandbox for that
step and destroys it when the step ends. Nothing is reused between steps or
between runs, so no state can leak from one execution into another.

Both languages sit behind the same contract:

| | JavaScript | Python |
| --- | --- | --- |
| Engine | Embedded interpreter | CPython compiled to WASI, on wasmtime |
| CPU bound | Interrupt handler | Fuel metering and epoch interruption |
| Memory | Hard cap, enforced by the host | Hard cap, enforced by the host |
| Wall clock | `timeout_ms`, default 30s | `timeout_ms`, default 30s |
| Filesystem | None | None — denied by WASI capability, not by policy |
| Network | Only the injected `http` client | Only the injected `http` client |

What is injected into the sandbox, and nothing else:

- `input` — the output of the preceding node
- `secrets` — only the names this node references, resolved for this
  environment, and redacted from every event payload the step writes
- `http` — the audited client; every request it makes emits `http.request` and
  `http.response` into the chain
- `log` — writes into the run's events, not to a console that vanishes

There is no `process`, no `os`, no `fs`, no `require` of anything outside the
standard library, and no ambient network stack.

## 4. It runs, on demand or on a schedule

The sandbox is created when the step is reached — by a manual run, a webhook,
or the scheduler firing a `trigger.cron` node. The path is identical in all
three cases, and so is the record.

Each execution writes the same events as any other node:

```
seq  1049  node.started     node enrich_lead
seq  1050  secret.resolved  name salesforce_token  env prod
seq  1051  http.request     POST api.salesforce.com  hash 4a2c…91be
seq  1052  http.response    201  hash 9d17…03ac
seq  1053  node.completed   node enrich_lead  duration 412ms
```

Every one carries a payload hash and links to the previous event's hash, so a
code node's execution is verifiable on exactly the same terms as everything
else. `trazium verify` does not have a special case for it.

## What this design refuses to do

- **Run the code at push time to check it.** Executing unreviewed source to
  decide whether it is safe to execute is circular.
- **Report a security score.** The analyser reports findings, which are
  specific and checkable. A score would be a summary of an incomplete analysis
  presented as a judgement.
- **Let a code node reach the network freely.** A transform that can call
  anywhere is not a transform, it is an unaudited integration.
- **Carry credentials into the definition.** The whole promotion model depends
  on a definition being the same artefact everywhere it runs.
