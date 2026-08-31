# Concepts

Nine ideas. Once they are in place the rest of Trazium follows from them, and
the parts that look unusual stop looking unusual.

---

## The log is the truth

Most systems keep a status column and write a log beside it for people. Here
it is the other way round: the log is what happened, and everything else —
the run's state, its duration, its step count, what the timeline draws — is a
projection of it that can be rebuilt.

That inversion is what makes the rest possible. A run that was interrupted
resumes by reading its own log rather than by trusting a status somebody wrote
before the process died. A replay reads the log to know which steps it may
skip. `verify` reads the log because there is nothing else to read.

Each event carries the hash of the one before it:

```
event_hash = blake3( canonical(event) || previous_event_hash )
```

So the events form a chain. Change one, remove one, reorder two, and every
hash after that point stops following. Nobody has to notice the edit; the
arithmetic notices.

The application role in the database holds no `UPDATE` or `DELETE` on the
events table. Not "does not use" — does not *have*. An event can only come
into existence through one code path, and no code path can change one
afterwards.

## A definition is content, not a name

You do not edit "the screening workflow". You push a version of it, and that
version is identified by the hash of its canonical form:

```
screening.yaml  →  e3b0c44298fc1c14…
```

Push the same file twice and nothing happens: same content, same version.
Change a comment and nothing happens either — the hash is over the canonical
form, which is the meaning rather than the typing.

**Canonical** means one JSON representation of the same value: keys sorted,
numbers formatted one way, text normalised. Two machines that disagree about
any of that would disagree about the hash, so this is pinned by golden vectors
shared between the Rust and the TypeScript implementations. A definition that
hashes differently in the CLI and the browser would be a definition nobody can
verify.

## Refs are pointers, and pointers move

An environment — `prod`, `staging`, whatever your pipeline calls them — is a
pointer at a version:

```
screening @ prod     → e3b0c44298fc…
screening @ staging  → 9f3ac21b77de…
```

`promote` moves a pointer. The version it moves away from still exists; the
version it points at does not change. This is `git` with the same reasoning
behind it, and for the same reason: "what is in production" and "what was in
production on the 4th" are different questions and both need answers.

A run pins the version it executes at the moment it starts. Promote a minute
later and that run still says which definition it ran — because "the workflow
was changed afterwards" is the first thing anybody asks when an execution is
questioned.

## A run is a walk with a record

A run starts at the trigger and walks the edges. Each step reads what the
previous one produced, so a template like `{{ order.reference }}` names a path
into that value.

Every step writes `step.started` before it acts and `step.completed` after.
Between them, a node that called something writes what it called — a model
call, an HTTP request — with the tokens or the status and the latency.

Steps are bounded: how many, for how long, how large a payload may be, how
many iterations an agent may take and how many tokens it may spend. A run that
exceeds one fails naming the number it broke and the number it was allowed.

**Payloads above 32 KiB** do not travel in the event. The event keeps the hash
and the bytes go to object storage — but the hash is inside the hashed event,
so a tampered blob is exactly as detectable as a tampered row.

## Replay is a second attempt, not an edit

When a run fails at step four of six, you do not fix the run. You replay it
from that step:

```bash
trazium replay 019402f1-… --from 87
```

That makes a **new** run. The failure stays in the log exactly as it happened
— a system where somebody can rewrite a failure into a success is the thing
this product exists to make impossible.

What the replay does not re-execute, it carries: each step the parent
completed before that position is written into the child's chain as its own
`step.completed`, holding `replayed_from {run, seq}`. So the child's log says
what actually ran this time, and that pointer says where the rest came from.
Both are walkable by `verify`. Neither takes the API's word for it.

## Secrets are named, never held

A definition refers to a secret and never contains one:

```yaml
config:
  credentials: "{{secrets.anthropic_key}}"
```

The value is stored encrypted per organisation and resolved into a copy of the
node's config in the moment before the step runs. It exists in the clear for
the length of that step and nowhere else.

Anything resolved is masked **before** the payload is hashed, not when
something reads it later. The log is append-only: a secret that reaches it
cannot be taken back, so the masking has to happen on the way in. What you see
in a record afterwards is the shape without the value:

```json
{ "authorization": "Bearer «redacted»" }
```

Promoting a definition that names a secret the target environment does not
have is refused, naming the secret — a failure at the moment somebody is
looking at the screen, rather than three hours into a run.

## Retention lets go of whole runs

A plan keeps history for a number of days, and past that a run is expired —
**entirely, or not at all.**

That is not tidiness. Every event carries the hash of the one before it, so
removing the first fifty events of a chain leaves the rest present, hashed, and
no longer verifiable: `verify` would report a divergence at the first surviving
event, and it would be *right*. A retention policy that manufactures
divergences teaches people to ignore them, which costs more than any disk it
saves. So a run goes whole, and only once it has finished — a three-day
approval waiting in somebody's inbox is work, not expired evidence.

The deletion is itself recorded. `retention.applied` lands in the
organisation's chain saying how many runs went and under which window, so a
history that stops in March explains itself rather than being a gap somebody
finds and has to ask about.

## A plan stops new work, never work in flight

The monthly allowance is checked when a run is *created*. A run that has
started always finishes, whatever the plan says while it is going — a limit
that stops work in flight is not a limit, it is an outage with a reason.

Before the refusal there are warnings, at 80% and 95%, in the same chain as
everything else. Nobody should learn their limit from a refusal.

## The editor is a view, not a second source

A workflow is a YAML file. The canvas draws it, and editing either one edits the
same document — move a node and the file changes, edit the file and the node
moves. Neither is a copy of the other, because a copy is a thing that can be
out of date.

That matters more than it sounds. The version you push is the hash of that
file, so what you built in the browser and what your pipeline pushes are the
same artefact, byte for byte. Build a workflow in the editor, download the
file, commit it, and CI pushes the identical version — the hash does not depend
on the route it took.

**Version control, without requiring one.** A version is addressed by its own
content, so nothing here knows what a commit is and any host stores it. There
is no GitHub integration to set up and none to be locked into: the artefact is
a file with a hash, which is the thing every version control system was built
to handle.

**Coordinates are optional, and absent is not (0, 0).** Somebody writing YAML
is describing a workflow, not a drawing, so `position` can be left out and a
file without it is laid out when something draws it — left to right by depth,
ordered within each column so the arrows cross as little as they can.

The inferred layout is never written back. If it were, pushing a hand-written
file would store a definition that differs from the one in your repository, and
the next `trazium diff` would report every node as moved, forever. So the file
is stored as it was written, and the drawing is recomputed each time. Drag one
node in the editor and the arrangement becomes yours — the file gains
coordinates for every node at once, because a layout is an arrangement rather
than a per-node opinion.

Which also makes *unplaced* a fact rather than a guess. A node deliberately
parked at the origin and a node nobody has placed are different things, and
while positions defaulted to zero there was no way to tell them apart.

---

## A cassette is a recorded run

A workflow is hard to test because the interesting nodes call things — a model,
an endpoint, a service that has to be up and costs money each time. A cassette
removes that: it is a run's outputs, captured once, and in cassette mode the
engine serves them instead of executing. No model is called, no endpoint is
touched, nothing is spent. The same graph, the same data, in CI, for free.

The match is by node and by **request** — the node's configuration together
with its input. Not by input alone, because the thing a prompt change changes
is the configuration. Key on both and a cassette catches an edited system
prompt: the request no longer matches the recording, and the run says so rather
than serving the stale answer as if nothing moved. `fail` (the default) stops
and names the drift; `live` executes what drifted, and is the one mode that can
make a real call.

It is consulted before secrets are resolved, over the definition's raw config,
so the request hashed at replay is the request hashed when the cassette was cut
— a resolved key the recording never saw would drift every time. And it is cut
from the log, not from a special mode, so any completed run can become a
fixture with one button.

## Fault injection tests the other half

A cassette proves a workflow does the right thing when its calls succeed. Fault
injection proves it does a sensible thing when they do not. A test run can carry
a map of node to fault, and the faulted node produces the fault instead of
executing — so no external call is made, and the workflow'"'"'s own error path is
what runs.

Three faults, three lessons. **timeout** and **500** fail the node, and the run
fails there — a workflow with no recovery stops where it broke, which is worth
seeing before a customer does. **malformed** is the sharp one: the node
*succeeds* with garbage, and the failure surfaces downstream, at whatever was
supposed to check the shape. A workflow that guards its inputs catches it at the
guard; one that does not carries the garbage until something falls over, and the
run tells you exactly where.

## A policy is what a workflow runs under

A workflow says what to do; a policy says what may not happen while it does it —
a token budget, a list of tools an agent may reach for, nodes that always need a
person, patterns that must not appear in what flows through a step. They are
separate documents on purpose. The person who writes a refund workflow is not
always the one who decides the ceiling on what a refund agent may spend, and a
policy bound by its own ref can change without anyone touching the workflow.

Same machinery as a definition: written in YAML with , hashed by
its canonical form, pushed and promoted like everything else. What is separate
is the binding — a ref of its own that says which policy a workflow runs under
in an environment. Tighten a budget and you have moved that ref, not deployed a
new workflow; the next run picks up the new policy, and every run records the
policy hash it ran under, so which rules governed a run is answerable from the
run.

The evaluator is pure and auditable: every check is a function of the policy and
one value — a token count, a tool name, a payload — with no model and no
opinion. That is what lets a regulator read a deny pattern and know exactly what
it forbids, and what lets the budget cut a runaway agent the same way every
time, with a  event that says the policy did it.

## A policy is what a workflow runs under

A workflow says what to do; a policy says what may not happen while it does it —
a token budget, a list of tools an agent may reach for, nodes that always need a
person, patterns that must not appear in what flows through a step. They are
separate documents on purpose. The person who writes a refund workflow is not
always the one who decides the ceiling on what a refund agent may spend, and a
policy bound by its own ref can change without anyone touching the workflow.

Same machinery as a definition: written in YAML with kind: policy, hashed by its
canonical form, pushed and promoted like everything else. What is separate is
the binding — a ref of its own that says which policy a workflow runs under in
an environment. Tighten a budget and you have moved that ref, not deployed a new
workflow; the next run picks up the new policy, and every run records the policy
hash it ran under, so which rules governed a run is answerable from the run.

The evaluator is pure and auditable: every check is a function of the policy and
one value — a token count, a tool name, a payload — with no model and no
opinion. That is what lets a regulator read a deny pattern and know exactly what
it forbids, and what lets the budget cut a runaway agent the same way every
time, with an event that says the policy did it.

## The two doors

Everything the application does, it does through `/v1`. There is no privileged
internal route: the browser holds a session, the CLI holds a key, and both
arrive at the same endpoints with the same rules.

The planes do not mix. A session token and an API key are told apart by their
shape, and there is no falling back from one to the other — a request's
identity must not depend on which attempt happened to succeed. An API key
cannot read the endpoints that manage keys; a session cannot pretend to be a
pipeline.

## The authority is human

Two controls, answering different questions.

**A kill-switch is a person reacting.** Stop this, now, and keep it stopped —
scoped to a workflow, an environment, or the whole organisation, because the
blast radius of an incident usually is. Three things happen in that order and
the order is the point: new runs are refused first, then the queue is drained,
then everything still going is asked to stop. A switch that stopped what was
running while the queue kept starting more would have stopped nothing.

Nothing is killed. Runs stop at their next checkpoint, through the same
cooperative signal a person pressing pause uses, so the log never says a run
was doing something it never finished.

**Releasing takes two steps.** The first describes what is about to be
released and returns a token; the second echoes it back. A switch a distracted
click can release is a switch nobody trusts enough to engage, and the pause
between the two is the feature. Releasing means new runs may start again — it
does not restart anything. The engine is not going to guess which of a hundred
cancelled runs somebody still wanted, and silently resuming them is the second
incident.

**A boundary is a decision made in advance.** Actions this organisation does
not delegate, whatever a workflow says — and a workflow does not get a vote,
which is the entire point: the people who write workflows are not the people
who decide which actions need a person. A run that reaches one waits at an
ordinary approval, with the reason somebody wrote when they drew the line. The
same approval as any other, deliberately: a person deciding whether an agent
may move money should meet one mechanism, and the evidence a regulator reads
should have one shape.

Both need `admin`. `write` runs workflows; these end them, and a deploy key
should not be able to stop a company. Every activation is a row that is closed
rather than deleted — who stopped what, when, why, and who let it go.

## Where a tenant lives

Every table carrying customer data is behind row-level security, keyed on the
organisation the current transaction declared. Not a `WHERE` clause somebody
has to remember — a policy the database enforces, forced even for the table's
owner.

The handful of operations that happen *before* a tenant is known — resolving a
token to an organisation, finding interrupted runs across all of them —
each go through one narrow function that returns one thing and nothing else.

---

## Reading further

- **[Nodes](nodes.md)** — what you can put in a definition.
- **[API](api.md)** · **[CLI](cli.md)** — the surfaces.
- **[Architecture](architecture.md)** — components and data flow.
- **[Security](security-checklist.md)** — what is protected and how, with what
  is not yet done written as not yet done.
