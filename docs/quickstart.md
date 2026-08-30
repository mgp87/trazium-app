# Quickstart

Ten minutes from nothing to a run you can prove happened. Twice — once from
the terminal, once from the application — because they are the same product
through two doors and you should see that for yourself.

You need an account, an organisation (the first person to sign in makes one),
and a terminal.

---

## 1 · A token

The CLI authenticates with an API key. Make one in the application under
**API tokens**, scoped `read`, `write`, `deploy`, then:

```bash
trazium login --token trz_api_9f3a_...
```

The secret is shown once, at the moment it is issued, and never again — the
server keeps an argon2 hash and the prefix. If you lose it, issue another and
revoke the first.

```bash
trazium whoami
# Acme (acme) — scopes: read, write, deploy
```

## 2 · A workflow

A workflow is a YAML file. Put this in `screening.yaml`:

```yaml
version: 1
name: screening

nodes:
  - id: inbound
    type: trigger.webhook

  - id: gate
    type: logic.branch
    config: { on: decision }

  - id: accepted
    type: validate.assert
    config: { path: decision, equals: advance }

  - id: recorded
    type: logic.merge

edges:
  - { from: inbound, to: gate }
  - { from: gate, to: accepted, when: advance }
  - { from: gate, to: recorded }
  - { from: accepted, to: recorded }
```

Four nodes and a decision. `gate` reads `decision` from whatever started the
run and leaves by the edge labelled with that value; an edge with no `when` is
the default, which is what makes a branch total rather than a trap.

Check it without a network, an account or a token:

```bash
trazium validate screening.yaml
# ok    screening.yaml  6d269374b8e89d00…  screening
```

That hash is the definition's identity. The same file always produces it, on
any machine, in any order — it is a hash of the canonical form, not of the
bytes you happened to save.

## 3 · Push and promote

```bash
trazium push screening.yaml
# 6d269374b8e89d00…  screening  screening.yaml

trazium promote screening --env prod --def screening.yaml
# screening @ prod: nothing -> 6d269374b8e8
```

Two separate acts on purpose. **Push** stores a version, addressed by its
content — pushing the same file twice is quiet and lands on the same version.
**Promote** moves an environment's pointer to one. The version is immutable;
the pointer moves. That is the whole versioning model, and it is why a run can
say which definition it executed rather than which one is current.

The promotion is an event with your name on it. So is every one after it.

## 4 · Run it

```bash
trazium runs
```

Nothing yet. Start one from the application (**Run now** on the workflow), or
by posting to the API:

```bash
curl -X POST https://api.trazium.com/v1/runs \
  -H "authorization: Bearer $TRAZIUM_TOKEN" \
  -H 'content-type: application/json' \
  -d '{"workflow": "screening", "input": {"decision": "advance"}}'
```

Then:

```bash
trazium runs
# 019402f1-…  completed   screening          prod       412ms  6d269374b8e8

trazium logs 019402f1-…
# ok    inbound                  12ms
#          1  run.started        user:you
#          2  step.started       runtime
#          3  step.completed     runtime
# ok    gate                     4ms
# …
```

`trazium logs` is the run read as steps: what ran, how long it took, what it
spent. In the application the same fold is the **timeline**, and clicking a
step shows exactly what went in and what came out.

## 5 · Prove it

```bash
trazium verify 019402f1-…
# run 019402f1-…  chain head 7d4a1f6b2c9d
#   ok    chain.walk       142 events, every hash follows its predecessor
#   ok    payload.hashes   every payload matches the hash inside its event
#   ok    definition       the version this run executed still resolves
# exit 0
```

This is the point of the product. Every event carries the hash of the one
before it, so the log is a chain: change any event, or remove one, and every
hash after it stops following. `verify` walks it and exits **1** naming the
exact position where it stops adding up — which makes it a CI gate, not a
dashboard:

```yaml
- run: trazium verify ${{ steps.run.outputs.run_id }}
```

That is the first run, both ways. Everything after this is more node types and
more places the log is useful.

---

## Where to go next

- **[Concepts](concepts.md)** — runs, the log, refs and environments, replay.
  Twenty minutes, and the rest of the product stops being surprising.
- **[Nodes](nodes.md)** — what each node type does and what it takes.
- **[API](api.md)** and **[CLI](cli.md)** — the two surfaces, in full.
- **[GitOps recipe](../examples/gitops/README.md)** — push and promote from CI,
  with `verify` as the gate.

## If something did not work

**`trazium: authentication failed`** — the token is wrong, revoked, or from
another organisation. `trazium whoami` says which organisation a token belongs
to; if it says nothing, log in again.

**`screening has nothing promoted to prod`** — the workflow exists and the
version exists, but no environment points at it. That is `promote`.

**A run stays `pending`** — nothing has claimed it. Either no worker is
running, or the organisation is at its concurrency limit and this run is
queued behind others. `trazium dash` shows both.

**`this build cannot execute X yet`** — the node type is valid in a definition
but not yet executable by the engine. [Nodes](nodes.md) marks which is which,
and the marking is generated from the code rather than written by hand.
