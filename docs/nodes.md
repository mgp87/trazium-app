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
trigger.*  logic.branch  logic.merge  logic.filter  logic.loop
validate.assert  code.custom
model.llm  model.agent   approval
connection.http  connection.slack  connection.email
connection.rag  connection.graphrag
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
| `logic.branch` | ✅ | Leaves by the edge labelled with a value — read from a field, or computed by an expression. An unlabelled edge is the default, which is what makes a branch total. |
| `logic.merge` | ✅ | A join in the drawing, a pass-through in the execution. |
| `logic.filter` | ✅ | Branches `kept` or `dropped` on an expression. Not a failure: a webhook that did not match is not an error. |
| `logic.loop` | ✅ | Maps a script over a list, capped. |
| `logic.wait` | ⬜ | Pause for a duration. |

```yaml
- id: gate
  type: logic.branch
  config: { on: decision }      # the field that decides

edges:
  - { from: gate, to: approve, when: reject }
  - { from: gate, to: advance }               # the default
```

A branch can also decide by expression, when the answer is computed rather
than read. The value it produced goes in the log, so "why did it go that way"
is answerable without re-running anything:

```yaml
- id: gate
  type: logic.branch
  config:
    expression: input.order.total > 1000 ? "review" : "auto"
```

A filter is the same idea with two answers, and it is deliberately not a
failure — a run that stopped because nothing matched is a run that did its job:

```yaml
- id: only_eu
  type: logic.filter
  config:
    expression: input.order.currency === "EUR"

edges:
  - { from: only_eu, to: process, when: kept }
  - { from: only_eu, to: archive, when: dropped }
```

A loop maps a script over a list. Each item gets `item`, `index` and the whole
`input`, and each runs in its own sandbox — an item that spins burns its own
budget rather than the loop's, and cannot leave anything behind for the next:

```yaml
- id: normalise
  type: logic.loop
  config:
    over: order.lines
    max_iterations: 1000        # the default; exceeding it fails the step
    expression: '{ sku: item.sku, total: item.qty * item.price }'
```

The cap is the point. A list that arrived from a webhook is a list somebody
else decided the length of. Exceeding it fails the step naming both numbers
rather than quietly doing the first hundred.

**This is not a sub-graph repeated.** Running the nodes downstream once per
item is a different feature, and calling this one by that name would promise
it.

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

An agent's edges are **what it may reach for, not what happens next**. The run's
path ends at the agent; whether a tool ran at all is the model's decision, and
what it decided is in the transcript. A tool is never executed a second time as
an ordinary step.

### The loop

Bounds stop a loop; this is about the loop being worth running. Three things go
wrong long before a budget notices.

**The context grows until the provider refuses the call** — and it grows
fastest in the runs that are *working*, because a tool that answers usefully
answers at length. So the history is compacted before the call that would have
overflowed, not after a provider error kills a run that had done all its work.

```yaml
- id: screen
  type: model.agent
  config:
    # ...
    loop:
      context:
        strategy: window          # window (default) or summarise
        max_input_tokens: 100000  # compact once a turn's input passes this
        keep_turns: 6             # kept verbatim
        model: claude-haiku-4-5   # only for `summarise`
      reflect_every: 5
      done_when:
        schema:
          type: object
          required: [decision]
      price_per_mtok: { input: 3.0, output: 15.0 }
```

When to compact is **measured, not estimated**: the provider reports exactly
how many input tokens the last call used, and that number is the size of the
context that produced it. Counting characters and dividing by four is a guess
that is wrong differently for every language.

`window` drops the oldest turns and **tells the model it has forgotten
something** — one that believes it remembers everything behaves differently
from one that knows it does not. `summarise` folds them into a paragraph
written by the model instead; it is not the default, because it costs a call
and a summary is itself lossy, and a run that can afford to forget its early
turns outright should. Either way what is kept goes into the *first* message —
appending a second user message where an assistant reply belongs is how a
compaction turns into a 400 — and the run records `agent.context_compacted`
with how many messages went and whether a summary was actually written.

Compaction is **on by default**, at 100k input tokens. A protection that only
helps people who already knew they needed it is not a protection.

**"The model stopped asking for tools" is a fact about the model, not about
the task.** `done_when.schema` makes finishing a claim the output has to
satisfy: an answer that does not match is sent back and the loop carries on
(still bounded by `max_iterations`, so a model that cannot produce one still
stops), and a *tool result* that does match ends the run there rather than
paying for another turn in which the model might change its mind. Either way
the run records `agent.satisfied` with the output that satisfied it.

**Nobody can see what a loop cost until it is over**, by which time the
decision to stop it has passed. Every turn now writes `agent.iteration` with
its input tokens, output tokens and latency as it happens, and the run page
draws them per turn with the compaction marked — a context that drops is the
protection working, and an unmarked drop reads as lost work.

A cost appears **only if the definition supplies `price_per_mtok`**. There is
no price catalogue in this build; a price without an effective date is a number
that quietly becomes wrong, and a wrong one here would be quoted.

`reflect_every: N` asks the model to take stock every N turns. A loop that has
gone wrong usually went wrong several turns ago, and the model is the only
thing in the room that can notice.

### The harness

A model is not an agent. An agent is a model plus the thing that decides which
of its requests become actions — so that thing is a block in the definition,
hashed with everything else. A different harness is a different version, and
which rules were in force during a run is in the run's own log.

```yaml
- id: refunds
  type: model.agent
  config:
    provider: anthropic
    model: claude-sonnet-4-5
    credentials: "{{secrets.anthropic_key}}"
    prompt: "Resolve this refund request."
    harness:
      on_violation: block          # block (default) or fail
      tools:
        refund:
          credentials: "{{secrets.stripe_write}}"   # scoped to this tool
          args_schema:                              # checked BEFORE the call
            type: object
            required: [amount, order]
            properties:
              amount: { type: integer, minimum: 1, maximum: 5000 }
          output_schema:                            # checked before the model sees it
            type: object
            required: [status]
            properties:
              status: { type: string, pattern: "^(refunded|declined)$" }
          retry: { attempts: 3, backoff_ms: 200 }
        lookup:
          credentials: "{{secrets.stripe_read}}"
      stop:
        consecutive_errors: 3
        output_matches: ["(?i)i cannot"]
```

| Rule | |
|---|---|
| **allowlist** | Naming any tool makes `tools` an allowlist. A tool drawn on the canvas but left out is refused — and is not even described to the model, so you do not pay for the tokens to tempt it. |
| **`args_schema`** | JSON Schema, checked **before the tool runs**. A model that asks to refund `-1` is refused at the door rather than after the money moved. |
| **`output_schema`** | The guard on the way back. Also JSON Schema — which is where `pattern` lives, so a regex guard and a shape guard are one language rather than two. |
| **`retry`** | Per tool, opt-in. The default is one attempt: the engine cannot know whether a call charged a card, so repeating one has to be your decision. Capped at 10. |
| **`credentials`** | Scoped per tool, not per agent. An agent that reads customers and issues refunds should not hold one key that does both — then a read tool compromised by its own input cannot move money. |
| **`stop`** | Consecutive failures, or the model saying something that means it is stuck. A loop that only counts iterations will happily burn ten of them repeating one error. |

**`block` refuses the call and tells the model why**; the run continues and it
gets to try something else. **`fail`** stops the run. Block is the default,
because most violations are a model being wrong rather than a system being
compromised, and killing a run over a malformed argument teaches people to
loosen their rules.

Every violation is a `harness.violation` event carrying the rule that fired,
the tool, what actually happened, and the hash of the harness that said so.

**A harness fails closed.** One that does not parse — an invalid schema, an
unknown action, a pattern that does not compile — stops the run at deploy
rather than being skipped. A control that silently does nothing when it is
misconfigured is worse than no control, because somebody is relying on it.

`on_violation: approval` is **not available yet** and is refused rather than
accepted quietly: resuming an approval re-enters the agent from the start,
which would re-run tools it already called.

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
| `connection.rag` | ✅ | Retrieval, from the service you already run. |
| `connection.graphrag` | ✅ | The same, from a knowledge graph: matches plus the entities and relations behind them. |
| `connection.s3` · `connection.sftp` | ⬜ | Object storage, file transfer. |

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

### Bring your own retrieval

Trazium does not host a vector database. One that insisted would be asking you
to move your corpus into a second place with a second set of access rules,
which is the opposite of the job — so these point at whatever you already run:
your pgvector, your Weaviate, your in-house service on an internal address.

```yaml
- id: context
  type: connection.rag
  config:
    provider: qdrant                       # or your own service; see below
    endpoint: https://qdrant.internal:6333
    credentials: "{{secrets.qdrant_key}}"
    index: policy-clauses
    vector: "{{ embed.vector }}"           # Qdrant searches on a vector
    top_k: 5
    filters: { must: [{ key: jurisdiction, match: { value: EU } }] }

- id: answer
  type: model.llm
  config:
    prompt: |
      Answer using only this:
      {{ context.context }}
```

The obvious question is why this is a node rather than a `connection.http`
with a body template. The answer is the shape of the answer. Every retrieval
service returns the same idea — matches, each with text and a score — under a
different name for it, so a workflow built on raw HTTP needs to know which
flavour it is talking to in *every* prompt downstream. This normalises once, at
the edge:

```json
{ "query": "...", "count": 5, "context": "the texts, joined",
  "matches": [{ "id": "…", "text": "…", "score": 0.91, "metadata": { … } }] }
```

Swapping providers becomes a change to one node instead of to every template
that quotes it.

### Providers

A `provider` fills in what is fixed about talking to one product: the path, the
header its key goes in, what it calls `top_k`, and where its answer lives. It is
**not an integration and it does not hide the endpoint** — you still say where
your cluster is, because on-prem is the case that matters most and a preset that
assumed a hostname would be useless for it. On-prem and managed are the same
entry; the difference is the hostname.

| `provider` | Searches on | Notes |
|---|---|---|
| `qdrant` | a vector | Self-hosted or Qdrant Cloud. Text comes from the payload you stored. |
| `pinecone` | text | Integrated inference — Pinecone embeds the question. The endpoint is the index host. |
| `elasticsearch` · `opensearch` | your query | The body is yours: what a semantic query looks like depends on your mapping. |
| `azure_ai_search` | text | |
| `milvus` | a vector | |
| `chroma` | text | Answers sideways, as parallel arrays; zipped back into matches for you. |
| `weaviate` | your GraphQL | The body is yours; the path, header and answer location are not. |
| `neo4j` | your Cypher | GraphRAG. Returns a header of field names and rows of values. |
| `neptune` | your openCypher | GraphRAG. |
| `custom` | whatever you built | The default. An endpoint, a JSON body, the same normalisation. |

**Text or vectors is the product's choice, not ours.** Some embed the question
themselves; others expect a vector and will read a missing one as an empty
search. A provider that needs one refuses without it rather than sending a query
that quietly returns your whole corpus in arbitrary order.

**Not preset on purpose:** anything authenticated with AWS SigV4 — Bedrock
Knowledge Bases, Neptune with IAM. Signing a request is not a header, and a
half-signed request that 403s is worse than an honest gap. Put a gateway that
signs in front and use `custom`. `pgvector` is not here either, because it is
Postgres: reach it with `connection.sql`.

### When your fields are not the usual ones

A preset's idea of where your text lives is a default, not a law — your
documents are under your field names. `matches`, `results`, `documents`,
`chunks`, `hits`, `data` and a bare list are all recognised; so are `text`,
`content`, `chunk`, `page_content` and `body` inside a match. If yours uses none
of them, say where to look with `matches_at: data.hits` and
`text_at: payload.passage`.

An explicit path that finds nothing is **an error rather than a quiet fall back
to guessing** — a workflow that ignores the path you wrote works right up until
the day your service adds a field.

Metadata is kept whole. Citations, permissions and filters all live there, and
a node that dropped what it did not recognise would be the reason a source link
cannot be rendered.

**GraphRAG** is the same node with a graph's answer. It sends `hops` and an
optional `entity` to start from, and reads back `entities` and `relations`
alongside the matches — under `entities`/`nodes`/`vertices` and
`relations`/`relationships`/`edges`/`triples`, or wherever `entities_at` and
`relations_at` say.

```yaml
- id: neighbourhood
  type: connection.graphrag
  config:
    provider: neo4j
    endpoint: https://neo4j.internal:7473
    database: contracts
    credentials: "{{secrets.neo4j_basic}}"
    entity: "{{ input.contract_id }}"
    hops: 2
    body:
      statement: >
        MATCH (c:Contract {id: $entity})-[*1..2]-(p:Person)
        RETURN p.id AS id, p.name AS text
```

Neo4j returns a header of field names and then rows of values, so a
`RETURN … AS text` lands where everything downstream looks for text. That shape
is why auto-detection alone was never enough: there is no object to detect.

Both go out through the same request path as every other connection, so the
SSRF guard, the timeouts, the size ceiling, the retry rules and the redactor
apply without being restated.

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
| `code.custom` | ✅ | JavaScript, sandboxed. |

```yaml
- id: shape
  type: code.custom
  config:
    code: |
      const names = input.people.map(p => p.name).sort();
      return { count: names.length, first: names[0] };
```

`code` is a body and `expression` is a value — the difference is which key you
used, not something the engine works out. (It used to guess by looking for the
word `return`, which turned `while (true) {}` into a syntax error where a
person expected a timeout. A heuristic that converts one failure into a
different failure is worse than a second key.)

**What a script can reach.** Nothing. There is no `fetch`, no `require`, no
file system, no network and no modules — not because a list forbids them but
because they do not exist in the runtime. Allow-lists are for things that
exist.

**What a script may spend.**

| | | |
|---|---|---|
| CPU | 2 seconds | `timeout_ms` per node, up to 10s |
| Memory | 128 MB | |
| Wall clock | 30 seconds | the outer backstop |

A script that exceeds its CPU fails the step saying so, and takes nothing else
with it: a fresh runtime per evaluation means there is nothing shared to
corrupt, and the worker that carried it picks up the next run normally. That
is tested with two runs at once — one spinning, one working — and the second
has to finish while the first is still burning.

For scale: a thousand-item `reduce` costs about a thousandth of the CPU budget.
The limit is for loops that do not end, not for work.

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
