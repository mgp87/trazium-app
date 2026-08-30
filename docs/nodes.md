# Node reference

A definition is nodes and the edges between them. This is every node type the
schema accepts, what it does, and — the part worth reading first — whether
this build can execute it.

**Two different things.** A definition may name any type in the vocabulary and
still be valid: the schema is the whole product's shape, and it is deliberately
ahead of the engine so that a workflow written today does not have to be
rewritten when a node lands. But a run that reaches a node this build cannot
execute fails, saying so by name. The **Runs** column below is generated from
the engine's own dispatch, so it cannot flatter itself.

<!-- executable:begin — checked by crates/api/tests/docs.rs -->
```
trigger.*  logic.branch  logic.merge  validate.assert
model.llm  model.agent   approval
connection.http  connection.slack  connection.email
```
<!-- executable:end -->

---

## Triggers

Every definition has exactly one trigger, and it is where a run starts. A
trigger hands the run whatever started it — the webhook's body, the schedule's
tick, the input a person typed.

| Type | Runs | What starts it |
|---|:--:|---|
| `trigger.webhook` | ✅ | A POST to a URL that is itself the credential, optionally with an HMAC signature. One token per workflow **and** environment, so staging cannot fire production. |
| `trigger.cron` | ✅ | A schedule. Claimed before it fires, so several processes ticking still produce one run. |
| `trigger.manual` | ✅ | A person pressing **Run now**, or `POST /v1/runs`. |
| `trigger.form` | ⬜ | A submitted form. |
| `trigger.inbox` | ⬜ | An arriving email. |

```yaml
- id: inbound
  type: trigger.webhook
  config:
    hmac: true          # require a signature over the body
```

## Logic

| Type | Runs | What it does |
|---|:--:|---|
| `logic.branch` | ✅ | Reads one value and leaves by the edge labelled with it. An unlabelled edge is the default, which is what makes a branch total. |
| `logic.merge` | ✅ | A join in the drawing, a pass-through in the execution. |
| `logic.filter` | ⬜ | Continue only when a condition holds. |
| `logic.loop` | ⬜ | Repeat over a list. |
| `logic.wait` | ⬜ | Pause for a duration. |

```yaml
- id: gate
  type: logic.branch
  config: { on: decision }      # the field that decides

edges:
  - { from: gate, to: approve, when: reject }
  - { from: gate, to: advance }               # the default
```

## Validation

| Type | Runs | What it does |
|---|:--:|---|
| `validate.assert` | ✅ | Fails the run when a value is not what the definition says it must be. The smallest node that can fail on purpose. |
| `validate.schema` | ⬜ | Check a value against a JSON Schema. |
| `validate.regex` | ⬜ | Check a string against a pattern. |
| `validate.pii` | ⬜ | Detect personal data before it travels. |
| `validate.guard` | ⬜ | A policy check as a step (F-110). |

```yaml
- id: accepted
  type: validate.assert
  config: { path: order.currency, equals: EUR }
```

## Models

| Type | Runs | What it does |
|---|:--:|---|
| `model.llm` | ✅ | One completion, with your own provider key. Records the model the provider actually returned — not the one you asked for — with prompt and response hashes, tokens and latency. |
| `model.agent` | ✅ | A loop the model drives: it thinks, reaches for a tool, is told what came back, thinks again. Its tools are the nodes it points at. |
| `model.embed` | ⬜ | Embeddings. |

```yaml
- id: score
  type: model.llm
  config:
    provider: anthropic
    model: claude-sonnet-4-5
    credentials: "{{secrets.anthropic_key}}"
    system: You score candidates.
    prompt: "Score {{ candidate.name }} for {{ role }}."
    max_tokens: 512
    schema:                       # optional; the answer is checked against it
      type: object
      required: [score, reason]
```

An **agent's tools are the nodes it points at** — drawn on the canvas,
versioned in the definition, impossible to widen at runtime. There is no
separate registry of capabilities to keep in step, and no way for a model to
acquire one mid-run.

```yaml
- id: screen
  type: model.agent
  config:
    provider: anthropic
    model: claude-sonnet-4-5
    credentials: "{{secrets.anthropic_key}}"
    prompt: "Screen this application."
    max_iterations: 6             # both bounds apply
    budget_tokens: 100000

edges:
  - { from: screen, to: clause_lookup }    # a tool
  - { from: screen, to: score_candidate }  # another
```

A loop that only counted could spend a fortune in ten turns on a long context;
one that only budgeted could spin cheaply forever. Both bounds are checked, and
hitting either stops the run cleanly with the turns so far kept.

## Connections

The nodes that touch the world. Everything above could be replayed on a laptop
with no network; these post the invoice.

| Type | Runs | What it does |
|---|:--:|---|
| `connection.http` | ✅ | A request the definition describes: method, URL, headers, body, all templated. |
| `connection.slack` | ✅ | A message to an incoming webhook. Its own node because Slack answers 200 while refusing a message. |
| `connection.email` | ✅ | One message through Resend. |
| `connection.sheets` | ⬜ | Append to a Google Sheet. Needs service-account OAuth. |
| `connection.sql` | ⬜ | Query a database. |
| `connection.s3` · `connection.sftp` · `connection.rag` | ⬜ | Object storage, file transfer, retrieval. |

```yaml
- id: notify_erp
  type: connection.http
  config:
    method: POST
    url: https://erp.example/orders
    timeout_ms: 5000
    retries: 2
    headers:
      authorization: "Bearer {{secrets.erp_key}}"
      content-type: application/json
    body: '{"reference": "{{ order.reference }}", "total": {{ order.total }}}'
    accept_status: [200, 201, 409]   # optional; default is any 2xx
```

**Retries are conservative on purpose.** A request that never got an answer is
repeated — whatever it was going to do, it did not. A *response* is only
retried for methods that mean the same thing twice, and only on statuses that
say "not now" rather than "no": a `POST` that answered 500 may have created the
thing and failed to say so, and repeating it is how somebody gets two invoices.

**Redirects are not followed.** A 302 to an internal address walks straight past
the guard that refuses internal addresses. Read the `location` header and make
the second request yourself if you need to.

**Where a request may go.** A URL pointing at loopback, a private range,
link-local, or a name with no domain is refused. A deployment with its services
on one network sets `TRAZIUM_ALLOW_INTERNAL_BASE_URLS` and takes that decision
knowingly.

## People

| Type | Runs | What it does |
|---|:--:|---|
| `approval` | ✅ | Stops and waits for a person. |
| `oversight.hotl` · `oversight.hic` | ⬜ | Live supervision (F-152) and command with a kill switch (F-153). |
| `oversight.killswitch` · `oversight.constraint` · `oversight.transparency` | ⬜ | Phase 2. |

```yaml
- id: approve
  type: approval
  config:
    question: "Reject this candidate?"
    assignee: recruiting@example.com
    timeout_minutes: 2880

edges:
  - { from: approve, to: notify, when: granted }
  - { from: approve, to: archive, when: denied }
```

A parked run holds no concurrency slot — a workflow waiting three days for a
manager costs nothing and blocks nobody. A decision re-queues it. The decision
is evidence: the actor and the comment land in the same chain as the step they
answer, so "who approved this, and what were they shown?" is answerable by
somebody who was not there.

Deciding works from the application, from the API with a key, or from a link in
an email signed for exactly one approval. Forwarding that email hands over one
decision, not an account. A timeout is a decision the definition made in
advance and is recorded like any other, with actor `timeout`.

## Integrations

`integration.*` — twenty-odd named services (GitHub, Jira, Stripe, HubSpot,
Notion, Salesforce…). None execute yet. They exist in the vocabulary so that a
definition written against one does not need rewriting when it lands, and so
the editor can offer them.

Until then, `connection.http` reaches any of them, and that is not a workaround
— an integration node is a `connection.http` with the URL, the auth shape and
the error handling already filled in.

## Code

| Type | Runs | What it does |
|---|:--:|---|
| `code.custom` | ⬜ | A sandboxed JavaScript step (F-023). |

---

## Templates

Any string in a config may read from the step's input:

```yaml
text: "Order {{ order.reference }} — {{ order.total }} EUR"
```

The path walks the value the previous step produced. `{{ secrets.name }}` is
different: it is resolved from your stored secrets in the moment before the
step runs, and masked out of the record afterwards.

Each step reads the one before it, so a value moves down the graph rather than
being available globally. A node that needs something from three steps back
reads it where the intervening step put it — usually under `input`.
