//! Executing a definition, one step at a time, with the log as the truth.
//!
//! The loop is deliberately dull: take the next node, write `step.started`,
//! run it, write `step.completed` or `step.failed`, move on. Every one of those
//! is a transaction, so a process that dies mid-run leaves a chain that says
//! exactly how far it got — and [`resume`] picks up from the first step that
//! never completed rather than replaying the ones that did.
//!
//! Cancellation is cooperative and durable: `POST /v1/runs/{id}/cancel` writes
//! an event, and the engine checks for it between steps. Not a signal, not a
//! channel — a fact in the database, so it survives the process that was asked
//! to stop and works when the run is executing on a different machine. That is
//! also the shape F-152's pause/resume needs.
//!
//! What this build can execute is small on purpose: triggers, branches, merges
//! and assertions — everything pure, no I/O. HTTP, code, models and the rest
//! arrive with F-022, F-023, F-024 and M3, and until then a definition that
//! uses one fails with a sentence naming the node and the feature, which is a
//! better answer than a step that silently does nothing.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use trazium_core::{canon, def::Definition, payload::PayloadStore};
use uuid::Uuid;

use crate::{
    EngineError,
    events::{NewEvent, append},
};

/// What `run_node` returns for an approval that has not been decided yet.
///
/// A sentinel rather than a variant, because an approval is the only node that
/// suspends and a third arm on every `match` would exist for one case. The
/// engine catches it immediately below; nothing else ever sees it.
const WAITING: &str = "\u{0}waiting-for-a-person";
/// A person pressed pause while an agent was mid-loop. The loop is in the log.
const PAUSING: &str = "\u{0}paused-by-a-person";
/// A person pressed stop while an agent was mid-loop.
const CANCELLING: &str = "\u{0}cancelled-by-a-person";

/// A run's state, which is a fold over its events. The names match the
/// `run_state` enum in the schema and the states the app already renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Pending,
    Running,
    WaitingApproval,
    /// Stopped by a person, and resumable.
    ///
    /// Not a kind of failure and not a kind of approval. An approval is the
    /// workflow asking; a pause is somebody interrupting, and the difference
    /// matters to everyone reading a list of runs — one is the design working,
    /// the other is a person with a hand on the brake.
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// What a run is allowed to consume, from `tenant_limits`.
///
/// Per tenant, not per build: an early-access customer and an enterprise one
/// run the same engine, and the difference between them is a row.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_run_minutes: i32,
    pub max_step_payload_mb: i32,
    pub max_steps: i32,
}

impl Default for Limits {
    /// The early-access tier, for an organisation billing has not reached yet.
    /// Matching the column defaults in 0002 — a run that hits one of these must
    /// hit the same number whether or not somebody has written the row.
    fn default() -> Self {
        Self {
            max_run_minutes: 30,
            max_step_payload_mb: 10,
            max_steps: 500,
        }
    }
}

impl Limits {
    pub async fn load(pool: &PgPool, org_id: Uuid) -> Result<Self, EngineError> {
        let mut tx = tenant_tx(pool, org_id).await?;
        let row = sqlx::query(
            "SELECT max_run_minutes, max_step_payload_mb, max_steps
               FROM tenant_limits WHERE org_id = $1",
        )
        .bind(org_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(row.map_or_else(Self::default, |r| Self {
            max_run_minutes: r.get("max_run_minutes"),
            max_step_payload_mb: r.get("max_step_payload_mb"),
            max_steps: r.get("max_steps"),
        }))
    }

    fn max_payload_bytes(&self) -> usize {
        (self.max_step_payload_mb.max(0) as usize) * 1024 * 1024
    }
}

/// Why a run was stopped rather than allowed to finish. Each carries the
/// number it broke and the number it was allowed, because "limit exceeded" on
/// its own tells a customer nothing they can act on.
#[derive(Debug, Clone, Copy)]
enum Exceeded {
    Time { minutes: i64, allowed: i32 },
    Steps { steps: i32, allowed: i32 },
    Payload { bytes: usize, allowed: usize },
}

impl Exceeded {
    fn limit(self) -> &'static str {
        match self {
            Self::Time { .. } => "max_run_minutes",
            Self::Steps { .. } => "max_steps",
            Self::Payload { .. } => "max_step_payload_mb",
        }
    }

    fn detail(self) -> String {
        match self {
            Self::Time { minutes, allowed } => {
                format!("this run has been going for {minutes} minutes; the limit is {allowed}")
            }
            Self::Steps { steps, allowed } => {
                format!("this run reached {steps} steps; the limit is {allowed}")
            }
            Self::Payload { bytes, allowed } => format!(
                "a step produced {bytes} bytes; the limit is {allowed} ({} MB)",
                allowed / (1024 * 1024)
            ),
        }
    }
}

/// Everything one execution needs. Passed rather than stored so the engine has
/// no state of its own between steps — which is what lets another process pick
/// up a run this one dropped.
pub struct Run {
    pub id: Uuid,
    pub org_id: Uuid,
    pub actor: String,
    /// Which environment's secrets this run resolves. A definition names
    /// `{{secrets.anthropic_api_key}}`; which value that is depends on where it
    /// is running, and that is the whole reason one definition hash can run
    /// everywhere.
    pub env: String,
}

/// Record that a run exists, what it was given, and what started it — in the
/// caller's transaction.
///
/// Separate from [`execute`] because the two happen at different times now: a
/// run is created and queued by a request, and executed later by whichever
/// worker has a slot. The input lives in this event, which is why the worker
/// needs nothing handed to it.
pub async fn start(
    tx: &mut sqlx::PgConnection,
    store: &PayloadStore,
    run: &Run,
    started: Value,
) -> Result<(), EngineError> {
    append(
        tx,
        store,
        run.org_id,
        NewEvent {
            run_id: run.id,
            event_type: "run.started".into(),
            actor: run.actor.clone(),
            node: None,
            // Composed by the caller: `{input, trigger}`. The origin belongs in
            // the same event as the input because "who started this?" and "with
            // what?" are one question about one moment.
            payload: started,
        },
    )
    .await?;
    Ok(())
}

/// Start a run that has just been created, or continue one that was
/// interrupted. Both paths are the same walk; the only difference is what the
/// log already says.
pub async fn execute(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    def: &Definition,
    input: Value,
) -> Result<State, EngineError> {
    let limits = Limits::load(pool, run.org_id).await?;
    /* Once per run. They change at the speed a policy changes, and re-reading
    them between every node would put a query on the hot path to protect
    against a race nobody has. */
    let boundaries = boundaries(pool, run.org_id).await?;
    /* The recording this run replays, if it was created in cassette mode. Read
    once: it does not change under a run, and loading it per node would be a
    query on the hot path. */
    let cassette = load_cassette(pool, store, run).await?;
    /* Faults injected into this run, by node. Read once with the cassette:
    both are set at creation and neither changes under the run. */
    let faults = load_faults(pool, run).await?;
    /* The policy this run is governed by, pinned at creation. Read once and
    threaded to the agent loop, which is where a budget cut has to happen. */
    let policy = load_policy(pool, run).await?;
    let started_at = started_at(pool, run).await?;

    let done = completed_steps(pool, run).await?;
    /* Steps a previous life of this run already spent count against the
    ceiling. A limit somebody could reset by restarting a process would not
    be a limit. */
    let mut steps = done.len() as i32;

    if done.is_empty() {
        /* `run.started` was written when the run was created — by `start`, in
        the transaction that made the row — so this only moves the
        projection. Writing it here as well, as this did until F-034's leak
        test read a whole log carefully, gave every run two of them. */
        set_state(pool, run, State::Running).await?;
    }

    /* What the previous step produced. The trigger's input starts it, and a
    resumed run picks it back up from the log rather than from memory. */
    let mut carried = input.clone();
    let mut current = start_node(def)?.to_string();

    loop {
        /* The checkpoint. Between steps, so a run is never stopped halfway
        through something — the intervention is bounded by how long one step
        takes, not by how long the run has left. */
        match control(pool, run).await? {
            Control::Carry => {}
            Control::Cancel { actor, reason } => {
                emit(
                    pool,
                    store,
                    run,
                    "run.cancelled",
                    None,
                    json!({ "actor": actor, "reason": reason }),
                )
                .await?;
                set_state(pool, run, State::Cancelled).await?;
                return Ok(State::Cancelled);
            }
            Control::Pause { actor, reason } => {
                emit(
                    pool,
                    store,
                    run,
                    "run.paused",
                    Some(&current),
                    /* Where it stopped, so the person who resumes it knows
                    what did not happen yet. The steps already completed are
                    in the log and are not repeated on resume. */
                    json!({ "actor": actor, "reason": reason, "at": current }),
                )
                .await?;
                set_state(pool, run, State::Paused).await?;
                return Ok(State::Paused);
            }
        }

        /* Checked between steps, like cancellation: a run is stopped at a
        boundary, never halfway through something. A wall clock rather than
        the engine's own accounting, because what a customer is paying for is
        elapsed time and a run that was queued or resumed spent some of it
        without this process watching. */
        let minutes = (Utc::now() - started_at).num_minutes();
        if minutes >= limits.max_run_minutes as i64 {
            return stop(
                pool,
                store,
                run,
                Exceeded::Time {
                    minutes,
                    allowed: limits.max_run_minutes,
                },
            )
            .await;
        }
        if steps >= limits.max_steps {
            return stop(
                pool,
                store,
                run,
                Exceeded::Steps {
                    steps,
                    allowed: limits.max_steps,
                },
            )
            .await;
        }

        let node = def
            .nodes
            .iter()
            .find(|n| n.id == current)
            .ok_or_else(|| EngineError::Unrunnable(format!("no node `{current}`")))?;

        let incoming = carried.clone();

        /* An action the organisation says nothing takes alone. Checked before
        the node runs and with no way for a definition to opt out — a boundary
        a workflow could lower would be a suggestion.

        It parks at an approval rather than failing: the answer is not "this
        must never happen", it is "a person decides this one". Approving it is
        the same act, and the same evidence, as any other approval. */
        let crossed = boundaries.iter().find(|b| b.covers(node));
        if let Some(boundary) = crossed
            && !approved_here(pool, run, &node.id, &done).await?
        {
            emit(
                pool,
                store,
                run,
                "boundary.reached",
                Some(&node.id),
                json!({
                    "type": node.kind,
                    "rule": boundary.node_kind,
                    /* The reason somebody wrote when they drew the line, shown
                    to whoever ends up approving. "Policy" is not something
                    anybody can act on. */
                    "reason": boundary.reason,
                }),
            )
            .await?;
            park_at_boundary(pool, store, run, node, &incoming, boundary).await?;
            return Ok(State::WaitingApproval);
        }

        /* A fault injected at this node, before anything else looks at it. It
        replaces execution — the point is the workflow's own error path, not
        the node's — so a timeout or a 500 fails the step and a malformed output
        succeeds with data the downstream nodes have to survive. No external
        call is made either way, which is what keeps a fault run cheap. */
        let injected: Option<Step> = match faults.get(&node.id).map(String::as_str) {
            Some(kind @ ("timeout" | "500")) => {
                emit(
                    pool,
                    store,
                    run,
                    "fault.injected",
                    Some(&node.id),
                    json!({ "type": node.kind, "fault": kind }),
                )
                .await?;
                let why = if kind == "timeout" {
                    format!("injected fault: `{}` timed out", node.id)
                } else {
                    format!("injected fault: `{}` answered 500", node.id)
                };
                emit(
                    pool,
                    store,
                    run,
                    "step.failed",
                    Some(&node.id),
                    json!({ "type": node.kind, "error": why }),
                )
                .await?;
                emit(
                    pool,
                    store,
                    run,
                    "run.failed",
                    Some(&node.id),
                    json!({ "error": why }),
                )
                .await?;
                set_state(pool, run, State::Failed).await?;
                return Ok(State::Failed);
            }
            Some("malformed") => {
                emit(
                    pool,
                    store,
                    run,
                    "fault.injected",
                    Some(&node.id),
                    json!({ "type": node.kind, "fault": "malformed" }),
                )
                .await?;
                /* Valid JSON, wrong shape: the node "succeeded" and handed the
                next step something it did not expect. A downstream validate or
                a branch reading a field is what turns this into a visible,
                different outcome — which is the whole point of the fault. */
                Some(Step::out(json!({
                    "__fault__": "malformed",
                    "note": "this output was replaced by an injected fault",
                })))
            }
            _ => None,
        };

        /* Cassette mode: the recording answers, and nothing is executed.
        Consulted here — before `materialise`, over the raw definition node —
        so the request hashed at replay is the request hashed when the cassette
        was cut. Materialise resolves `{{secrets.x}}` to a real value the
        recording never saw, so hashing after it would drift every time.

        Pure nodes are skipped: they are deterministic and their branch label
        is routing the cassette does not carry, so a branch reruns rather than
        being served a value with no edge. */
        let from_cassette: Option<Step> = match (&cassette, run_pure(node, &incoming).is_none()) {
            (Some(cassette), true) => {
                use crate::cassette::{Policy, Reply};
                match cassette.consult(node, &incoming) {
                    Reply::Hit(output) => {
                        emit(
                            pool,
                            store,
                            run,
                            "cassette.hit",
                            Some(&node.id),
                            json!({ "type": node.kind }),
                        )
                        .await?;
                        Some(Step::out(output))
                    }
                    // `live`: fall through to real execution — the one path
                    // that can make a call, taken only when asked for.
                    _ if cassette.policy == Policy::Live => {
                        emit(
                            pool,
                            store,
                            run,
                            "cassette.live",
                            Some(&node.id),
                            json!({ "type": node.kind }),
                        )
                        .await?;
                        None
                    }
                    /* Drift and miss are different findings and get
                    different words: a prompt changed since the recording is
                    not the same as a node it never saw. Under `fail`,
                    either stops the run — the message is the test's value. */
                    other => {
                        let why = if matches!(other, Reply::Miss) {
                            format!(
                                "cassette miss at `{}`: this node is not in the \
                                     recording, and `fail` will not reach the network",
                                node.id
                            )
                        } else {
                            format!(
                                "cassette drift at `{}`: its request changed since \
                                     the recording — a prompt, a setting or its input differs",
                                node.id
                            )
                        };
                        emit(
                            pool,
                            store,
                            run,
                            "step.failed",
                            Some(&node.id),
                            json!({ "type": node.kind, "error": why }),
                        )
                        .await?;
                        emit(
                            pool,
                            store,
                            run,
                            "run.failed",
                            Some(&node.id),
                            json!({ "error": why }),
                        )
                        .await?;
                        set_state(pool, run, State::Failed).await?;
                        return Ok(State::Failed);
                    }
                }
            }
            _ => None,
        };

        /* Whether this step's output came from a fault or a cassette rather
        than from executing. Those paths do not emit `step.completed` themselves
        — the live branch does it inline, and a resumed step already has one in
        the log — so it is written once, below, for exactly these. */
        let served = injected.is_some() || from_cassette.is_some();

        let step = if let Some(faulted) = injected {
            faulted
        } else if let Some(from_cassette) = from_cassette {
            from_cassette
        } else if let Some(recorded) = output_of(pool, store, run, &node.id, &done).await? {
            // Already done, in a previous life of this process. Not repeated.
            recorded
        } else {
            /* The value exists in the clear for exactly as long as this step
            takes. What was resolved is remembered so that anything written
            afterwards can be masked, in case a customer put a reference
            somewhere it ends up echoed. */
            let (node, redactor) = match materialise(pool, run, node).await {
                Ok(resolved) => resolved,
                Err(why) => {
                    emit(
                        pool,
                        store,
                        run,
                        "step.failed",
                        Some(&node.id),
                        json!({ "type": node.kind, "error": why }),
                    )
                    .await?;
                    emit(
                        pool,
                        store,
                        run,
                        "run.failed",
                        Some(&node.id),
                        json!({ "error": why }),
                    )
                    .await?;
                    set_state(pool, run, State::Failed).await?;
                    return Ok(State::Failed);
                }
            };
            let node = &node;

            emit_redacted(
                pool,
                store,
                run,
                "step.started",
                Some(&node.id),
                json!({
                    "type": node.kind,
                    "input": incoming,
                    /* What this step was configured with, which is half of
                       "what happened" and the reason the redactor exists: a
                       resolved secret would otherwise be written here. */
                    "config": node.config,
                }),
                &redactor,
            )
            .await?;

            /* An approval already decided is not a pause — it is a step whose
            answer arrived while nobody was executing. Read before the node
            is run, because running it would suspend the run again. */
            if node.kind == "approval"
                && let Some(decided) = decision_of(pool, run, &node.id).await?
            {
                emit(
                    pool,
                    store,
                    run,
                    &format!("approval.{}", decided.0),
                    Some(&node.id),
                    json!({ "actor": decided.1, "comment": decided.2 }),
                )
                .await?;
                emit(
                    pool,
                    store,
                    run,
                    "step.completed",
                    Some(&node.id),
                    json!({
                        "type": node.kind,
                        "output": incoming,
                        "branch": decided.0,
                    }),
                )
                .await?;

                steps += 1;
                carried = incoming.clone();
                match next_node(def, &node.id, Some(&decided.0))? {
                    Some(next) => {
                        current = next;
                        continue;
                    }
                    None => {
                        emit(
                            pool,
                            store,
                            run,
                            "run.completed",
                            None,
                            json!({ "output": carried }),
                        )
                        .await?;
                        set_state(pool, run, State::Completed).await?;
                        return Ok(State::Completed);
                    }
                }
            }

            match run_node(pool, store, run, def, node, &incoming, policy.as_ref()).await {
                Ok(step) => {
                    /* Sized before it is written: an oversized payload that
                    reached the log would already have cost the storage the
                    limit exists to bound. */
                    let bytes = canon::canonicalise(&step.output)
                        .map(|c| c.len())
                        .unwrap_or(0);
                    if bytes > limits.max_payload_bytes() {
                        emit(
                            pool,
                            store,
                            run,
                            "step.failed",
                            Some(&node.id),
                            json!({ "type": node.kind, "error": "payload too large" }),
                        )
                        .await?;
                        return stop(
                            pool,
                            store,
                            run,
                            Exceeded::Payload {
                                bytes,
                                allowed: limits.max_payload_bytes(),
                            },
                        )
                        .await;
                    }

                    /* The call's own event, before the step completes: a run
                    that dies between the two still says the model was
                    asked, which is the half that costs money. */
                    if let Some(metrics) = &step.metrics {
                        /* The projection follows the event, as always. A run's
                        token count is the sum of what its model calls
                        reported, so it is added here rather than computed
                        later from a scan nobody would run. */
                        count_tokens(pool, run, metrics).await?;
                        emit(
                            pool,
                            store,
                            run,
                            called_event(&node.kind),
                            Some(&node.id),
                            metrics.clone(),
                        )
                        .await?;
                    }

                    emit_redacted(
                        pool,
                        store,
                        run,
                        "step.completed",
                        Some(&node.id),
                        json!({
                            "type": node.kind,
                            "output": step.output,
                            "branch": step.branch,
                        }),
                        &redactor,
                    )
                    .await?;
                    step
                }
                /* An agent stopped mid-loop because somebody asked it to.
                The loop's state is already in `agent.paused`; this only ends
                the run's turn, and the checkpoint at the top of the outer loop
                writes `run.paused` on the next pass. Handing it back rather
                than writing the ending here is what keeps one writer per
                ending. */
                Err(why) if why == PAUSING || why == CANCELLING => continue,

                /* The pause. Recorded, parked, and — because the worker
                releases its claim when this returns — not holding a
                concurrency slot while a person thinks. */
                Err(why) if why == WAITING => {
                    park(pool, store, run, node, &incoming).await?;
                    return Ok(State::WaitingApproval);
                }
                Err(why) => {
                    emit(
                        pool,
                        store,
                        run,
                        "step.failed",
                        Some(&node.id),
                        json!({ "type": node.kind, "error": why }),
                    )
                    .await?;
                    emit(
                        pool,
                        store,
                        run,
                        "run.failed",
                        Some(&node.id),
                        json!({ "error": why }),
                    )
                    .await?;
                    set_state(pool, run, State::Failed).await?;
                    return Ok(State::Failed);
                }
            }
        };

        /* A served output records its `step.completed` here, so a cassette hit
        and a malformed fault both leave a coherent timeline — a node with an
        output but no completion reads as a run that stopped where it did not. */
        if served {
            emit(
                pool,
                store,
                run,
                "step.completed",
                Some(&node.id),
                json!({ "type": node.kind, "output": step.output, "branch": step.branch }),
            )
            .await?;
        }

        steps += 1;
        carried = step.output.clone();

        let Some(next) = next_node(def, &node.id, step.branch.as_deref())? else {
            emit(
                pool,
                store,
                run,
                "run.completed",
                None,
                json!({ "output": step.output }),
            )
            .await?;
            set_state(pool, run, State::Completed).await?;
            return Ok(State::Completed);
        };
        current = next;
    }
}

/// Stop a run because it asked for more than its tenant is allowed.
///
/// A failure, not a crash: the run ends in the same state any other failure
/// ends in, and the event says which limit, what it was, and what was allowed —
/// which is the difference between a customer changing their workflow and a
/// customer opening a ticket.
async fn stop(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    exceeded: Exceeded,
) -> Result<State, EngineError> {
    emit(
        pool,
        store,
        run,
        "run.failed",
        None,
        json!({
            "error": "limit_exceeded",
            "limit": exceeded.limit(),
            "detail": exceeded.detail(),
            "docs": "https://trazium.dev/operate/limits/",
        }),
    )
    .await?;
    set_state(pool, run, State::Failed).await?;
    Ok(State::Failed)
}

/// The trigger. A definition has exactly one (F-013 refuses anything else), so
/// there is no ambiguity about where a run begins.
fn start_node(def: &Definition) -> Result<&str, EngineError> {
    def.nodes
        .iter()
        .find(|n| n.kind.starts_with("trigger."))
        .map(|n| n.id.as_str())
        .ok_or_else(|| EngineError::Unrunnable("this definition has no trigger".into()))
}

/// Which edge to leave by.
///
/// A branch picks the edge whose `when` matches the value at its configured
/// path; everything else takes its single outgoing edge. An unlabelled edge is
/// the default, which is what makes a branch total rather than a way to lose a
/// run.
fn next_node(
    def: &Definition,
    from: &str,
    branch: Option<&str>,
) -> Result<Option<String>, EngineError> {
    /* An agent's outgoing edges are the tools it may reach for, not the steps
    that follow it — that is what makes its reach reviewable on the canvas.
    Walking into them afterwards would run a tool a second time, which for a
    `logic.merge` is invisible and for a `connection.http` is a second POST.
    The path ends at the agent; what it did is in its transcript. */
    if def
        .nodes
        .iter()
        .any(|n| n.id == from && n.kind == "model.agent")
    {
        return Ok(None);
    }

    let outgoing: Vec<_> = def.edges.iter().filter(|e| e.from == from).collect();
    if outgoing.is_empty() {
        return Ok(None);
    }
    if outgoing.len() == 1 && outgoing[0].when.is_none() {
        return Ok(Some(outgoing[0].to.clone()));
    }

    let chosen = branch
        .and_then(|b| outgoing.iter().find(|e| e.when.as_deref() == Some(b)))
        .or_else(|| outgoing.iter().find(|e| e.when.is_none()));

    match chosen {
        Some(edge) => Ok(Some(edge.to.clone())),
        None => Err(EngineError::Unrunnable(format!(
            "`{from}` produced a branch with no matching edge and no default"
        ))),
    }
}

/// What a step produced, and where it says to go next.
///
/// The two are separate because a branch *routes*: it decides which edge to
/// leave by without changing what the next node receives. Folding the decision
/// into the output would mean every node downstream of a branch reading past a
/// routing envelope to find its actual input.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub output: Value,
    pub branch: Option<String>,
    /// What the step cost, when it cost anything: the provider, the model the
    /// provider actually ran, hashes of the prompt and response, tokens and
    /// latency. Recorded in its own event beside the step.
    pub metrics: Option<Value>,
}

impl Step {
    fn out(output: Value) -> Self {
        Self {
            output,
            branch: None,
            metrics: None,
        }
    }
}

/// What one node does.
///
/// Pure: input in, output out, no I/O and no clock. That is why a resumed run
/// cannot double an effect — there are no effects yet. When there are (F-024),
/// each node kind documents its own idempotency and this signature grows the
/// context it needs.
/// The policy this run is governed by, loaded from the hash pinned on it.
///
/// `None` for a run under no policy, which is almost all of them today. A run
/// that names a policy it cannot load is a run somebody believes is governed
/// and is not, so — like the harness — an unreadable policy is a failure, not a
/// silent fall-through; here it surfaces as an unrunnable run.
async fn load_policy(
    pool: &PgPool,
    run: &Run,
) -> Result<Option<trazium_core::policy::Policy>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row: (Option<String>, Option<Value>) = sqlx::query_as(
        "SELECT r.policy_hash, d.content
           FROM runs r
           LEFT JOIN definitions d
             ON d.org_id = r.org_id AND d.def_hash = r.policy_hash
          WHERE r.id = $1",
    )
    .bind(run.id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    let (Some(hash), content) = row else {
        return Ok(None);
    };

    /* The content stored with the definition is the policy's canonical JSON.
    Parse it from there rather than fetching text — it is already the exact
    bytes the hash was taken over. */
    let content = content
        .ok_or_else(|| EngineError::Unrunnable(format!("this run's policy {hash} is gone")))?;
    let source = serde_json::to_string(&content)
        .map_err(|e| EngineError::Unrunnable(format!("this run's policy is unreadable: {e}")))?;
    trazium_core::policy::Policy::parse(&source)
        .map(Some)
        .map_err(|e| EngineError::Unrunnable(format!("this run's policy will not parse: {e}")))
}

/// The faults injected into this run, by node. Empty for an ordinary run.
///
/// A map of node id to fault kind (`timeout`, `500`, `malformed`), stored on
/// the run at creation. Read once — like the cassette, it does not change under
/// a run — and defensively: an unreadable faults column is treated as no
/// faults rather than a reason to refuse a run somebody is watching.
async fn load_faults(
    pool: &PgPool,
    run: &Run,
) -> Result<std::collections::HashMap<String, String>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let raw: Option<Value> = sqlx::query_scalar("SELECT faults FROM runs WHERE id = $1")
        .bind(run.id)
        .fetch_one(&mut *tx)
        .await
        .ok()
        .flatten();
    tx.commit().await?;

    Ok(raw
        .and_then(|v| v.as_object().cloned())
        .map(|map| {
            map.into_iter()
                .filter_map(|(node, kind)| kind.as_str().map(|k| (node, k.to_string())))
                .collect()
        })
        .unwrap_or_default())
}

/// The cassette a run replays, if it was created in cassette mode.
///
/// `None` for an ordinary run, which is almost all of them — the columns are
/// NULL and this is one cheap query. A run that names a cassette it cannot load
/// is a failure, not a silent fall-through to live execution: the whole promise
/// of the mode is that nothing external is touched, and a run that could not
/// find its recording and ran anyway would break exactly that.
async fn load_cassette(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
) -> Result<Option<crate::cassette::Cassette>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT cassette_body_hash, cassette_policy FROM runs WHERE id = $1")
            .bind(run.id)
            .fetch_one(&mut *tx)
            .await
            .ok();
    tx.commit().await?;

    let Some((Some(hash), policy)) = row else {
        return Ok(None);
    };

    let bytes = store
        .get(&hash)
        .await
        .map_err(|e| EngineError::Unrunnable(format!("this run's cassette is gone: {e}")))?;
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|e| EngineError::Unrunnable(format!("this run's cassette is unreadable: {e}")))?;

    let policy = crate::cassette::Policy::parse(policy.as_deref().unwrap_or("fail"));
    crate::cassette::Cassette::parse(&body, policy)
        .map(Some)
        .ok_or_else(|| EngineError::Unrunnable("this run's cassette is not a cassette".into()))
}

async fn run_node(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    def: &Definition,
    node: &trazium_core::def::Node,
    input: &Value,
    policy: Option<&trazium_core::policy::Policy>,
) -> Result<Step, String> {
    if let Some(done) = run_pure(node, input) {
        return done;
    }

    match node.kind.as_str() {
        /* The first node with an effect, and the reason this function is async
        and takes a run at all. Everything in `run_pure` could be tested with
        a value; this one spends a customer's money. */
        "model.llm" => call_model(node, input).await,

        /* An agent is the model node in a loop, with the workflow's own nodes
        as its tools. It needs the definition, because what it may reach for
        is drawn there. */
        "model.agent" => run_agent(pool, store, run, def, node, input, policy).await,

        /* JavaScript, which is the one place a customer's text becomes
        instructions. It runs with nothing to reach for and a clock the engine
        holds — see `sandbox`. */
        "code.custom" => script(node, input, "return input").await,

        /* A branch whose answer is computed rather than read. The value it
        produced is the edge label, and it goes in the log — "why did it go
        that way" is answerable without re-running anything. */
        "logic.branch" => {
            let decided = script(node, input, "return true").await?;
            Ok(Step {
                output: input.clone(),
                branch: Some(scalar(&decided.output)),
                metrics: Some(json!({ "decided": decided.output })),
            })
        }

        /* A filter is a script that answers yes or no. It stops the run
        rather than failing it: a webhook that did not match is not an error,
        and a workflow that logged one as a failure would teach somebody to
        ignore its failures. */
        "logic.filter" => match script(node, input, "return true").await {
            Ok(step) => {
                let kept = !matches!(step.output, Value::Bool(false) | Value::Null);
                Ok(Step {
                    output: input.clone(),
                    branch: Some(if kept { "kept" } else { "dropped" }.into()),
                    metrics: None,
                })
            }
            Err(why) => Err(why),
        },

        /* A loop maps a script over a list, capped. It is not a sub-graph
        repeated — that is a different feature, and calling this one by that
        name would promise it. */
        "logic.loop" => run_loop(node, input).await,

        /* The nodes that touch the world. Everything above this line could be
        replayed on a laptop with no network; these post the invoice, and the
        difference is why they carry their own retry rules. */
        "connection.http" => crate::actions::http(node, input).await,
        "connection.slack" => crate::actions::slack(node, input).await,
        "connection.email" => crate::actions::email(node, input).await,

        /* Bring your own retrieval: these point at whatever the customer
        already runs. Two kinds rather than one because a graph answer carries
        entities and relations a plain one does not, and a workflow that has to
        check whether they are there is a workflow that gets it wrong. */
        "connection.rag" => crate::retrieval::retrieve(node, input, false).await,
        "connection.graphrag" => crate::retrieval::retrieve(node, input, true).await,

        /* The only node that stops rather than doing something. It is not an
        error and not a failure: the run waits for a person, and waiting is
        what it was asked to do. */
        "approval" => Err(WAITING.to_string()),

        other => Err(format!(
            "this build cannot execute `{other}` yet — node `{}`",
            node.id
        )),
    }
}

/// The nodes that are a function of their input and nothing else.
///
/// Separate because purity is worth protecting: these are testable with a value
/// and no database, they cannot double an effect on resume, and keeping them in
/// one place makes it obvious which nodes are not.
///
/// `None` when this node is not one of them.
fn run_pure(node: &trazium_core::def::Node, input: &Value) -> Option<Result<Step, String>> {
    /* An inner function so `?` inside an arm returns the step's error rather
    than "this node is not pure" — two different answers that must not share
    an escape hatch. */
    fn pure(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
        match node.kind.as_str() {
            // A trigger hands the run its input, whatever started it.
            k if k.starts_with("trigger.") => Ok(Step::out(input.clone())),

            /* A branch reads one value and names the edge to take. The canvas
            already labels edges, so the definition says which value decides and
            the edges say what each answer means. */
            "logic.branch" => {
                let path = node
                    .config
                    .get("on")
                    .and_then(|v| v.as_str())
                    .ok_or("a branch needs `on: <field>` to decide by")?;
                Ok(Step {
                    // Pass-through: whoever is next reads what came in, not a
                    // wrapper describing how it got there.
                    output: input.clone(),
                    branch: Some(scalar(at(input, path))),
                    metrics: None,
                })
            }

            // Merge is a join in the drawing and a pass-through in the execution.
            "logic.merge" => Ok(Step::out(input.clone())),

            /* An assertion is the smallest node that can fail on purpose, which
            makes it the one worth having before the engine can do anything
            else: a workflow that cannot fail is not a workflow anyone needs to
            govern. */
            "validate.assert" => {
                let path = node
                    .config
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or("an assertion needs `path`")?;
                let expected = node
                    .config
                    .get("equals")
                    .ok_or("an assertion needs `equals`")?;
                let actual = at(input, path);
                if actual == expected {
                    Ok(Step::out(input.clone()))
                } else {
                    Err(format!("`{path}` is {actual}, expected {expected}"))
                }
            }

            other => Err(format!("`{other}` is not a pure node")),
        }
    }

    /* A branch that decides by expression runs a script, so it is not pure and
    is handled with the rest. The field form is, and stays here — it is the
    common one and needs no sandbox to answer. */
    if node.kind == "logic.branch" && node.config.contains_key("expression") {
        return None;
    }

    match node.kind.as_str() {
        k if k.starts_with("trigger.")
            || matches!(k, "logic.branch" | "logic.merge" | "validate.assert") =>
        {
            Some(pure(node, input))
        }
        // Anything else has an effect, and is somebody else's problem.
        _ => None,
    }
}

/// A model call: render the prompt, ask, check the shape.
///
/// Touches no database. Its key and everything else it needs came in the
/// materialised config, which is what a node having exactly one place to get a
/// secret from buys.
async fn call_model(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
    let config = |key: &str| node.config.get(key).and_then(|v| v.as_str()).unwrap_or("");
    let provider = config("provider");
    let model = config("model");
    if provider.is_empty() || model.is_empty() {
        return Err("a model node needs `provider` and `model`".into());
    }

    /* Already resolved: `materialise` replaced every `{{secrets.*}}` in this
    node's config before the step began, which is the one place a value is
    decrypted. Resolving again here would be a second place to get it wrong
    — and briefly was, until F-034's leak test caught it. */
    let api_key = config("credentials");
    if api_key.is_empty() {
        return Err("a model node needs `credentials` naming a stored key".into());
    }

    let prompt = crate::llm::render(config("prompt"), input);
    let system = Some(crate::llm::render(config("system"), input)).filter(|s| !s.is_empty());

    let completion = crate::llm::complete(crate::llm::Call {
        provider,
        model,
        base_url: Some(config("base_url")),
        api_key,
        system: system.as_deref(),
        prompt: &prompt,
        max_tokens: node
            .config
            .get("max_tokens")
            .and_then(|v| v.as_i64())
            .unwrap_or(1024),
        temperature: node.config.get("temperature").and_then(|v| v.as_f64()),
        tools: &[],
        history: &[],
    })
    .await
    .map_err(|e| e.to_string())?;

    /* When the definition asked for a shape, the response has to keep it. A
    structured promise that is not checked is a string the next node will
    misread. */
    let output = match node.config.get("schema") {
        Some(schema) => crate::llm::structured(&completion.text, schema)?,
        None => json!(completion.text),
    };

    Ok(Step {
        output: json!({
            "input": input,
            "prompt": prompt,
            "response": completion.text,
            "output": output,
        }),
        branch: None,
        /* The metrics belong to the step, not to a separate table: an audit
        that has to join two stores to say what a model cost is an audit
        nobody runs. */
        metrics: Some(completion.as_event(provider, &prompt)),
    })
}

/// `a.b.c` into a JSON value. Missing is null, never an error: a branch on an
/// absent field is a branch that takes its default, not a run that dies.
fn at<'v>(value: &'v Value, path: &str) -> &'v Value {
    let mut at = value;
    for part in path.split('.') {
        at = match at.get(part) {
            Some(next) => next,
            None => return &Value::Null,
        };
    }
    at
}

/// How an edge label compares to a value: as the text somebody typed on the
/// canvas.
fn scalar(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/* ------------------------------------------------------- the log as state */

/// The steps this run has already finished, from the chain.
async fn completed_steps(pool: &PgPool, run: &Run) -> Result<BTreeSet<String>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let rows = sqlx::query(
        "SELECT node FROM events
         WHERE run_id = $1 AND event_type = 'step.completed' AND node IS NOT NULL",
    )
    .bind(run.id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(|r| r.get::<String, _>("node"))
        .collect())
}

/// An event's payload, wherever it ended up.
///
/// Above the inline threshold (F-003) the row keeps NULL and the bytes go to
/// the store, addressed by the hash that is inside the hashed event. Anything
/// reading a payload back has to know that — a reader that only looks at the
/// column sees `null` for exactly the payloads big enough to matter, and says
/// nothing about it.
async fn payload_of(
    store: &PayloadStore,
    inline: Option<Value>,
    payload_hash: &str,
) -> Result<Value, EngineError> {
    if let Some(payload) = inline {
        return Ok(payload);
    }
    let bytes = store.get(payload_hash).await?;
    serde_json::from_slice(&bytes)
        .map_err(|e| EngineError::Unrunnable(format!("stored payload unreadable: {e}")))
}

/// The output a completed step recorded, so a resumed run continues with what
/// it produced rather than running it again.
async fn output_of(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    node: &str,
    done: &BTreeSet<String>,
) -> Result<Option<Step>, EngineError> {
    if !done.contains(node) {
        return Ok(None);
    }
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row = sqlx::query(
        "SELECT payload, payload_hash FROM events
         WHERE run_id = $1 AND node = $2 AND event_type = 'step.completed'
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(run.id)
    .bind(node)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    let Some(row) = row else { return Ok(None) };
    let recorded = payload_of(
        store,
        row.get::<Option<Value>, _>("payload"),
        &row.get::<String, _>("payload_hash"),
    )
    .await?;

    Ok(Some(Step {
        // A resumed step is not called again, so it has no new metrics.
        metrics: None,
        output: recorded.get("output").cloned().unwrap_or(Value::Null),
        // The routing decision is recorded with the step, so a resumed run
        // leaves by the same edge it would have the first time.
        branch: recorded
            .get("branch")
            .and_then(|b| b.as_str())
            .map(str::to_string),
    }))
}

/// One step a replay carries over rather than running again.
pub struct Reused {
    pub node: String,
    /// Where it came from in the parent's chain, which is what makes the
    /// child's copy checkable rather than merely plausible.
    pub seq: i64,
    /// The parent's `step.completed` payload, exactly as it was recorded.
    pub payload: Value,
}

/// The steps a run completed before `seq` — what a replay from there reuses.
///
/// Strictly before: the step the seq belongs to is the one somebody asked to
/// run again, so it is not in this list and neither is anything after it.
///
/// Payloads come back whole, from the store when they spilled. A replay that
/// carried an empty object for every step over the inline limit would resume
/// from nothing and look like it worked.
pub async fn reusable_steps(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    before: i64,
) -> Result<Vec<Reused>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let rows = sqlx::query(
        "SELECT seq, node, payload, payload_hash FROM events
          WHERE run_id = $1 AND event_type = 'step.completed'
            AND node IS NOT NULL AND seq < $2
          ORDER BY seq",
    )
    .bind(run.id)
    .bind(before)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut steps = Vec::with_capacity(rows.len());
    for row in rows {
        steps.push(Reused {
            node: row.get("node"),
            seq: row.get("seq"),
            payload: payload_of(
                store,
                row.get::<Option<Value>, _>("payload"),
                &row.get::<String, _>("payload_hash"),
            )
            .await?,
        });
    }
    Ok(steps)
}

/// Has somebody asked this run to stop? Read between steps, from the database,
/// so the answer survives whichever process is executing.
/// What a person has asked this run to do, if anything.
///
/// Cooperative, and deliberately so. There is no signal sent to a process and
/// nothing is killed: the request is an event, the engine reads it at a
/// checkpoint, and stopping happens at a boundary where the run is coherent. A
/// run torn down mid-step is a run whose log says it was doing something it
/// never finished, which is worse than one that took two more seconds to stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    Carry,
    Cancel { actor: String, reason: String },
    Pause { actor: String, reason: String },
}

/// The last thing anybody asked for, resolved from the log.
///
/// The log is the truth here too: a resume is not the deletion of a pause, it
/// is a later event that supersedes it. Which means the history of every
/// intervention survives, and "who paused this, and who let it go again" is a
/// question the chain answers.
async fn control(pool: &PgPool, run: &Run) -> Result<Control, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row: Option<(String, String, Value)> = sqlx::query_as(
        "SELECT event_type, actor, payload FROM events
         WHERE run_id = $1
           AND event_type IN ('run.cancel_requested', 'run.pause_requested', 'run.resume_requested')
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(run.id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    let Some((event_type, actor, payload)) = row else {
        return Ok(Control::Carry);
    };
    let reason = payload
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    Ok(match event_type.as_str() {
        /* Cancellation is not superseded by a later resume: it is the end, and
        a run that was cancelled and then resumed by a race should stay
        cancelled. It only appears here as the newest event, so a cancel after
        a resume wins and a resume after a cancel cannot happen — the API
        refuses to resume a cancelled run. */
        "run.cancel_requested" => Control::Cancel { actor, reason },
        "run.pause_requested" => Control::Pause { actor, reason },
        _ => Control::Carry,
    })
}

async fn emit(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    event_type: &str,
    node: Option<&str>,
    payload: Value,
) -> Result<(), EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    append(
        &mut tx,
        store,
        run.org_id,
        NewEvent {
            run_id: run.id,
            event_type: event_type.into(),
            actor: run.actor.clone(),
            node: node.map(str::to_string),
            payload,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The projection. Written after the event that justifies it, never instead of
/// one.
async fn set_state(pool: &PgPool, run: &Run, state: State) -> Result<(), EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    sqlx::query(
        "UPDATE runs
            SET state = $2::run_state,
                ended_at = CASE WHEN $2 IN ('completed','failed','cancelled') THEN now() END,
                duration_ms = CASE WHEN $2 IN ('completed','failed','cancelled')
                                   THEN (EXTRACT(EPOCH FROM (now() - started_at)) * 1000)::bigint
                              END,
                steps = (SELECT count(*) FROM events
                          WHERE run_id = $1 AND event_type = 'step.completed')
          WHERE id = $1",
    )
    .bind(run.id)
    .bind(state.as_str())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn tenant_tx(
    pool: &PgPool,
    org_id: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, EngineError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(org_id.to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/* --------------------------------------------------------------- recovery */

/// Runs that were executing when a process stopped.
///
/// Called at boot. Each is continued from the first step that never completed,
/// which is the difference between "we lost your run" and a pause nobody
/// noticed.
///
/// Since F-021 this is the belt to the queue's braces: a worker that dies has
/// its claim released by the reaper, and this pass catches anything that
/// predates the queue or slipped past it.
pub async fn resume_orphans(pool: &PgPool, store: &PayloadStore) -> Result<usize, EngineError> {
    /* Boot has no tenant to scope by and RLS would hand an unscoped connection
    nothing, so this one read goes through a SECURITY DEFINER function
    (0012). Everything the engine writes afterwards is tenant-scoped again,
    per run. */
    let rows = sqlx::query(
        "SELECT out_run_id, out_org_id, out_env, out_content FROM app_interrupted_runs()",
    )
    .fetch_all(pool)
    .await?;

    let mut resumed = 0;
    for row in rows {
        let run = Run {
            id: row.get("out_run_id"),
            org_id: row.get("out_org_id"),
            actor: "engine:recovery".into(),
            env: row.get("out_env"),
        };
        let content: Value = row.get("out_content");
        let def: Definition = serde_json::from_value(content)
            .map_err(|e| EngineError::Unrunnable(format!("stored definition unreadable: {e}")))?;

        // The input is in the run's own first event, which is why nothing else
        // has to remember it.
        let input = input_of(pool, store, &run).await?;
        execute(pool, store, &run, &def, input).await?;
        resumed += 1;
    }
    Ok(resumed)
}

/// Run a node's script over its input.
///
/// Two keys, and the difference is which one the definition used rather than
/// anything this function guesses:
///
///   expression: input.total * 1.21        # a value
///   code: |                                # a body
///     const rate = input.vat ?? 0.21;
///     return input.total * (1 + rate);
///
/// It guessed once — "does it contain `return`?" — and `while (true) {}`
/// became `return (while (true) {})`, which is a syntax error where a customer
/// expected a timeout. A heuristic that turns one failure into a different
/// failure is worse than a second config key.
async fn script(
    node: &trazium_core::def::Node,
    input: &Value,
    default: &str,
) -> Result<Step, String> {
    let wrapped = match (
        node.config.get("code").and_then(|v| v.as_str()),
        node.config.get("expression").and_then(|v| v.as_str()),
    ) {
        (Some(body), _) => body.to_string(),
        (None, Some(expression)) => format!("return ({expression})"),
        (None, None) => default.to_string(),
    };

    let limits = crate::sandbox::Limits {
        cpu: node
            .config
            .get("timeout_ms")
            .and_then(|v| v.as_u64())
            .map(|ms| std::time::Duration::from_millis(ms.clamp(50, 10_000)))
            .unwrap_or_else(|| crate::sandbox::Limits::default().cpu),
        ..crate::sandbox::Limits::default()
    };

    let started = std::time::Instant::now();
    let output = crate::sandbox::evaluate(&wrapped, input, limits)
        .await
        .map_err(|e| e.to_string())?;

    Ok(Step {
        output,
        branch: None,
        metrics: Some(json!({ "latency_ms": started.elapsed().as_millis() as u64 })),
    })
}

/// `logic.loop` — a script over each item of a list.
///
/// The cap is the point. A list that arrives from a webhook is a list somebody
/// else decided the length of, and a loop over ten thousand items is ten
/// thousand chances to spend a customer's afternoon. Exceeding it fails the
/// step saying both numbers, rather than quietly doing the first hundred.
async fn run_loop(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
    let path = node
        .config
        .get("over")
        .and_then(|v| v.as_str())
        .ok_or("a loop needs `over: <field>` naming the list")?;

    let found = at(input, path);
    let items: &Vec<Value> = match &found {
        Value::Array(items) => items,
        other => {
            return Err(format!(
                "`{path}` is {}, and a loop needs a list",
                type_of(other)
            ));
        }
    };

    let max = node
        .config
        .get("max_iterations")
        .and_then(|v| v.as_u64())
        .unwrap_or(1_000) as usize;
    if items.len() > max {
        return Err(format!(
            "`{path}` has {} items and this loop allows {max}",
            items.len()
        ));
    }

    /* One runtime per item rather than one for the list: an item that spins
    burns its own two seconds and not the whole loop's, and an item cannot
    leave anything behind for the next one. It costs microseconds — QuickJS
    starts far faster than the step that produced the list. */
    let started = std::time::Instant::now();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let scoped = json!({ "item": item, "index": index, "input": input });
        let step = script(node, &scoped, "return input.item")
            .await
            .map_err(|why| format!("item {index}: {why}"))?;
        out.push(step.output);
    }

    Ok(Step {
        output: json!({ "input": input, "items": out }),
        branch: None,
        metrics: Some(json!({
            "iterations": out_len(&out),
            "latency_ms": started.elapsed().as_millis() as u64,
        })),
    })
}

fn out_len(items: &[Value]) -> usize {
    items.len()
}

/// What something is, for a sentence a person reads.
fn type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "missing",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// What a step's own call is recorded as.
///
/// A model call and an HTTP call both leave an event beside the step, and both
/// carry what a person needs when the step is the one that cost money or took
/// the time. They are not the same event, though — one has tokens and a model
/// name, the other a status and a URL — and a reader filtering the log for
/// model calls should not find a Slack message among them.
fn called_event(kind: &str) -> &'static str {
    if kind.starts_with("connection.") {
        "http.called"
    } else {
        "llm.called"
    }
}

/// Add one model call's tokens to the run's running total.
///
/// The events are the record and this is a projection of them — which is why
/// it is an increment rather than a recount: the same event that says the model
/// was asked is the one this follows, and a total assembled from anywhere else
/// could disagree with the log.
async fn count_tokens(pool: &PgPool, run: &Run, metrics: &Value) -> Result<(), EngineError> {
    let spent = metrics["input_tokens"].as_i64().unwrap_or(0)
        + metrics["output_tokens"].as_i64().unwrap_or(0);
    if spent == 0 {
        return Ok(());
    }

    let mut tx = tenant_tx(pool, run.org_id).await?;
    sqlx::query("UPDATE runs SET tokens = tokens + $2 WHERE id = $1")
        .bind(run.id)
        .bind(spent)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// When the run began, from the projection. The engine needs a start it can
/// trust across processes, and `runs.started_at` is written once.
async fn started_at(pool: &PgPool, run: &Run) -> Result<DateTime<Utc>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let at: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT started_at FROM runs WHERE id = $1")
        .bind(run.id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(at.unwrap_or_else(Utc::now))
}

pub async fn input_of(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
) -> Result<Value, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row = sqlx::query(
        "SELECT payload, payload_hash FROM events
          WHERE run_id = $1 AND event_type = 'run.started' ORDER BY seq LIMIT 1",
    )
    .bind(run.id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    let Some(row) = row else {
        return Ok(Value::Null);
    };
    let started = payload_of(
        store,
        row.get::<Option<Value>, _>("payload"),
        &row.get::<String, _>("payload_hash"),
    )
    .await?;
    Ok(started.get("input").cloned().unwrap_or(Value::Null))
}

/// One agent node: ask, let it reach for a tool, run that tool, ask again.
///
/// The tools are the nodes this one points at, so the loop is executing the
/// same graph the rest of the run executes — a tool call is a step, run by the
/// same code, with the same limits. What makes it an agent is only that the
/// model chooses the order.
///
/// Every turn writes `agent.decision` before the tool runs. A run that dies
/// mid-thought still says what it had decided to do, which is the half that
/// matters when somebody asks why.
async fn run_agent(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    def: &Definition,
    node: &trazium_core::def::Node,
    input: &Value,
    governing: Option<&trazium_core::policy::Policy>,
) -> Result<Step, String> {
    let bounds = crate::agent::Bounds::of(node);

    /* The harness is read first and its problems are fatal. A run that
    proceeds with a harness it could not understand is a run somebody believes
    is governed and is not — see `harness`. */
    let harness = crate::harness::Harness::of(node)?;

    let mut tools = crate::agent::tools_of(def, &node.id);
    if let Some(harness) = &harness {
        /* A forbidden tool is not offered in the first place. The check before
        every call is still there and is the one that matters — a model can
        name a tool it was never told about — but there is no reason to put a
        temptation in the prompt and pay for the tokens to describe it. */
        if !harness.tools.is_empty() {
            tools.retain(|t| harness.rules(&t.name).is_some());
        }
    }
    if tools.is_empty() {
        return Err(format!(
            "`{}` is an agent with no tools — connect the nodes it may use",
            node.id
        ));
    }

    let config = |key: &str| node.config.get(key).and_then(|v| v.as_str()).unwrap_or("");
    let api_key = config("credentials");
    if api_key.is_empty() {
        return Err("an agent needs `credentials` naming a stored key".into());
    }

    let prompt = crate::llm::render(config("prompt"), input);
    let system = Some(crate::llm::render(config("system"), input)).filter(|s| !s.is_empty());

    let mut history: Vec<Value> = Vec::new();
    let mut transcript: Vec<Value> = Vec::new();
    let mut spent = 0i64;
    let mut iteration = 0i64;
    /* Reset by any call that works. What a stop condition counts is a loop
    going nowhere, not a total — one flaky call in twenty is a flaky call. */
    let mut consecutive_errors = 0u32;
    /* What the last call reported its input cost. Measured rather than
    estimated: the provider knows exactly how big the context was, and
    counting characters and dividing by four is a guess that is wrong
    differently for every language. */
    let mut last_input_tokens = 0i64;

    let policy = crate::agent::Policy::of(node)?;

    /* A pause that landed in the middle of this loop last time. Restored
    rather than restarted: an agent resumed from scratch would call every tool
    it had already called, and a control that costs a second payment is a
    control nobody uses. */
    if let Some(resumed) = paused_loop(pool, store, run, &node.id)
        .await
        .map_err(|e| e.to_string())?
    {
        history = resumed.history;
        transcript = resumed.transcript;
        spent = resumed.spent;
        iteration = resumed.iteration;
        last_input_tokens = resumed.last_input_tokens;
    }

    loop {
        /* The second checkpoint. Between steps is not enough for an agent: one
        step can be twenty model calls and several minutes, and a person who
        pressed stop should not have to wait for the whole loop to finish. */
        match control(pool, run).await.map_err(|e| e.to_string())? {
            Control::Carry => {}
            Control::Cancel { .. } => {
                /* Handed back to the outer loop, which owns cancellation and
                will write `run.cancelled` at its own checkpoint. Two writers
                for one ending is how a log grows two of them. */
                return Err(CANCELLING.to_string());
            }
            Control::Pause { actor, reason } => {
                emit(
                    pool,
                    store,
                    run,
                    "agent.paused",
                    Some(&node.id),
                    json!({
                        "actor": actor,
                        "reason": reason,
                        "iteration": iteration,
                        "tokens": spent,
                        /* The loop itself, so resuming continues the
                        conversation rather than starting a new one. It is a
                        payload like any other: large ones spill to the store
                        and the chain keeps their hash. */
                        "history": history,
                        "transcript": transcript,
                        "last_input_tokens": last_input_tokens,
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
                return Err(PAUSING.to_string());
            }
        }

        /* The policy's budget, checked before the node's own bounds. A policy
        is the organisation's ceiling and a workflow cannot raise it, so it cuts
        first — and it cuts with an event, because "an agent ran away and the
        policy stopped it" is exactly what a policy is for and exactly what an
        audit will ask about. */
        if let Some(policy) = governing
            && let Some(violation) = policy.over_budget(spent, iteration)
        {
            emit(
                pool,
                store,
                run,
                "policy.violation",
                Some(&node.id),
                json!({
                    "rule": violation.rule,
                    "detail": violation.detail,
                    "action": "block",
                    "iteration": iteration,
                    "tokens": spent,
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
            return Err(format!("policy stopped this run: {}", violation.detail));
        }

        if let Some(why) = bounds.exceeded(iteration, spent) {
            /* A clean stop, with the transcript so far kept: an agent that hit
            its budget has still done work somebody needs to see. */
            return Err(format!("{why} — {} turns recorded", transcript.len()));
        }

        /* Compacted before the call that would have overflowed, not after
        the provider refuses it. A run that dies on a context error has done
        all its work and produced nothing. */
        if policy.should_compact(last_input_tokens) {
            let summary = if policy.compaction == crate::agent::Compaction::Summarise {
                summarise(node, &history, config("provider"), api_key).await
            } else {
                None
            };

            if let Some((smaller, dropped)) =
                crate::agent::compact(&history, policy.keep_turns, summary.as_deref())
            {
                emit(
                    pool,
                    store,
                    run,
                    "agent.context_compacted",
                    Some(&node.id),
                    json!({
                        "iteration": iteration,
                        "strategy": match policy.compaction {
                            crate::agent::Compaction::Window => "window",
                            crate::agent::Compaction::Summarise => "summarise",
                        },
                        "input_tokens_before": last_input_tokens,
                        "messages_dropped": dropped,
                        "messages_kept": smaller.len(),
                        /* Whether the summary was actually written. A
                        summarise that fell back to a window is a different
                        run from one that summarised, and reading "summarise"
                        in the log should not imply a summary exists. */
                        "summarised": summary.is_some(),
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
                history = smaller;
            }
        }

        let completion = crate::llm::complete(crate::llm::Call {
            provider: config("provider"),
            model: config("model"),
            base_url: Some(config("base_url")),
            api_key,
            system: system.as_deref(),
            prompt: &prompt,
            max_tokens: node
                .config
                .get("max_tokens")
                .and_then(|v| v.as_i64())
                .unwrap_or(1024),
            temperature: node.config.get("temperature").and_then(|v| v.as_f64()),
            tools: &tools,
            history: &history,
        })
        .await
        .map_err(|e| e.to_string())?;

        spent += completion.input_tokens + completion.output_tokens;
        iteration += 1;
        last_input_tokens = completion.input_tokens;

        /* Per iteration, while the run is still going. A cost that only
        appears once the run is over is a cost nobody could have acted on. */
        emit(
            pool,
            store,
            run,
            "agent.iteration",
            Some(&node.id),
            json!({
                "iteration": iteration,
                "input_tokens": completion.input_tokens,
                "output_tokens": completion.output_tokens,
                "tokens_spent": spent,
                "latency_ms": completion.latency_ms,
                "context_tokens": completion.input_tokens,
                /* Only when the definition supplied a rate. There is no price
                catalogue in this build, and a price without an effective date
                is a number that quietly becomes wrong. */
                "cost": policy.cost(completion.input_tokens, completion.output_tokens),
            }),
        )
        .await
        .map_err(|e| e.to_string())?;

        let asked = completion.tool_uses.first();
        emit(
            pool,
            store,
            run,
            "agent.decision",
            Some(&node.id),
            crate::agent::decision_event(
                iteration,
                asked.map(|u| u.name.as_str()),
                &asked.map(|u| u.arguments.clone()).unwrap_or(Value::Null),
                &completion.text,
                spent,
            ),
        )
        .await
        .map_err(|e| e.to_string())?;

        transcript.push(json!({
            "iteration": iteration,
            "text": completion.text,
            "tool": asked.map(|u| u.name.clone()),
            "arguments": asked.map(|u| u.arguments.clone()),
        }));

        /* No tool asked for means the model answered, which is how the loop
        ends. Not a turn limit, not a magic token — the model deciding it is
        done, bounded by the two things above in case it does not. */
        let Some(use_) = asked else {
            /* Unless the definition said what finished looks like. "The model
            stopped asking for tools" is a fact about the model, not about the
            task, and a workflow that has declared a success schema means an
            answer that does not satisfy it is not an answer. It is sent back
            instead of accepted — bounded by the iteration limit, so a model
            that cannot produce one still stops. */
            if policy.done_when.is_some() {
                match policy.satisfied_by(&Value::String(completion.text.clone())) {
                    Some(output) => {
                        emit(
                            pool,
                            store,
                            run,
                            "agent.satisfied",
                            Some(&node.id),
                            json!({ "iteration": iteration, "by": "answer", "output": output }),
                        )
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                    None => {
                        if history.is_empty() {
                            history.push(json!({ "role": "user", "content": prompt }));
                        }
                        history.push(completion.assistant_message.clone());
                        history.push(json!({
                            "role": "user",
                            "content": "That is not a finished answer for this task: it does                                         not match the shape this workflow requires. Keep                                         working, or answer in that shape.",
                        }));
                        continue;
                    }
                }
            }

            return Ok(Step {
                output: json!({
                    "input": input,
                    "answer": completion.text,
                    "iterations": iteration,
                    "tokens": spent,
                    "transcript": transcript,
                }),
                branch: None,
                metrics: Some(agent_metrics(
                    &completion,
                    &policy,
                    config("provider"),
                    &prompt,
                    &harness,
                )),
            });
        };

        /* The tool is a node of this workflow, run by the same code as any
        other step. An agent cannot reach anything the definition does not
        draw, which is what makes its reach reviewable. */
        let tool_node = def
            .nodes
            .iter()
            .find(|n| n.id == use_.name)
            .ok_or_else(|| {
                format!(
                    "the model asked for `{}`, which is not a tool it has",
                    use_.name
                )
            })?;

        /* Everything the harness can decide without running anything: is this
        tool allowed, and are these arguments acceptable. Before the call, so a
        refund of -1 is a refused message rather than a refunded -1. */
        let mut refused = harness
            .as_ref()
            .and_then(|h| h.before(&use_.name, &use_.arguments));

        /* Credentials are scoped per tool rather than per agent. An agent that
        may read customers and issue refunds should not hold one key that does
        both — if the read tool is compromised by its own input, the key it
        holds cannot move money. */
        let scoped;
        let tool_node = match harness
            .as_ref()
            .and_then(|h| h.rules(&use_.name))
            .and_then(|r| r.credentials.as_deref())
        {
            Some(secret) if refused.is_none() => {
                let mut node = tool_node.clone();
                node.config
                    .insert("credentials".into(), Value::String(secret.into()));
                scoped = node;
                &scoped
            }
            _ => tool_node,
        };

        let result = if let Some(violation) = &refused {
            violation.as_refusal()
        } else {
            let retry = harness
                .as_ref()
                .and_then(|h| h.rules(&use_.name))
                .map(|r| r.retry)
                .unwrap_or_default();

            let mut attempt = 1;
            loop {
                match Box::pin(run_node(
                    pool,
                    store,
                    run,
                    def,
                    tool_node,
                    &use_.arguments,
                    None,
                ))
                .await
                {
                    Ok(step) => {
                        /* The guard on the way back. A tool that answered
                        something this workflow does not accept is not an
                        answer the model gets to reason from. */
                        match harness
                            .as_ref()
                            .and_then(|h| h.after(&use_.name, &step.output))
                        {
                            Some(violation) => {
                                let refusal = violation.as_refusal();
                                refused = Some(violation);
                                break refusal;
                            }
                            None => break step.output,
                        }
                    }
                    /* A tool that failed is an answer, not the end: the model
                    is told and gets to decide what to do about it — after the
                    harness has had the retries it asked for. Retrying is opt
                    in, because the engine cannot know whether a call charged a
                    card. */
                    Err(_) if attempt < retry.attempts => {
                        attempt += 1;
                        tokio::time::sleep(std::time::Duration::from_millis(
                            retry.backoff_ms * u64::from(attempt - 1),
                        ))
                        .await;
                    }
                    Err(why) => break json!({ "error": why }),
                }
            }
        };

        /* One place where a violation becomes a fact in the log, whichever
        rule produced it. `block` refuses this call and lets the model try
        something else; `fail` stops the run. */
        if let (Some(violation), Some(harness)) = (&refused, &harness) {
            let action = harness.action();
            emit(
                pool,
                store,
                run,
                "harness.violation",
                Some(&node.id),
                violation.event(iteration, action, &harness.hash),
            )
            .await
            .map_err(|e| e.to_string())?;

            if action == crate::harness::Action::Fail {
                return Err(violation.detail.clone());
            }
        }

        let failed = refused.is_some() || result.get("error").is_some();
        consecutive_errors = if failed { consecutive_errors + 1 } else { 0 };

        /* The two conditions that mean this is not going to work, checked long
        before an iteration budget would notice. */
        if let Some(harness) = &harness
            && let Some(stop) = harness.should_stop(consecutive_errors, &completion.text)
        {
            emit(
                pool,
                store,
                run,
                "harness.violation",
                Some(&node.id),
                stop.event(iteration, crate::harness::Action::Fail, &harness.hash),
            )
            .await
            .map_err(|e| e.to_string())?;
            return Err(stop.detail);
        }

        /* The question is asked once, at the top of the conversation. Every
        turn after it appends what the model said and what the tool answered,
        which is what the next turn reads. */
        if history.is_empty() {
            history.push(json!({ "role": "user", "content": prompt }));
        }
        history.push(completion.assistant_message.clone());
        history.push(crate::llm::tool_result(
            config("provider"),
            &use_.id,
            &use_.name,
            &result,
        ));

        /* A tool can finish the task. If the definition said what done looks
        like and this result is it, there is nothing to gain from another turn
        asking the model to agree — and the turn would cost money and could
        change its mind. */
        if let Some(output) = policy.satisfied_by(&result) {
            emit(
                pool,
                store,
                run,
                "agent.satisfied",
                Some(&node.id),
                json!({
                    "iteration": iteration,
                    "by": use_.name.clone(),
                    "output": output.clone(),
                }),
            )
            .await
            .map_err(|e| e.to_string())?;

            return Ok(Step {
                output: json!({
                    "input": input,
                    "answer": output,
                    "satisfied_by": use_.name,
                    "iterations": iteration,
                    "tokens": spent,
                    "transcript": transcript,
                }),
                branch: None,
                metrics: Some(agent_metrics(
                    &completion,
                    &policy,
                    config("provider"),
                    &prompt,
                    &harness,
                )),
            });
        }

        /* A pause to take stock, every N turns. A loop that has gone wrong
        usually went wrong several turns ago, and the model is the only thing
        in the room that can notice. */
        if policy.should_reflect(iteration) {
            history.push(json!({
                "role": "user",
                "content": "Before continuing: is this working? Say briefly what you have                             established, what is still unknown, and whether your approach                             should change. Then carry on.",
            }));
            emit(
                pool,
                store,
                run,
                "agent.reflected",
                Some(&node.id),
                json!({ "iteration": iteration, "every": policy.reflect_every }),
            )
            .await
            .map_err(|e| e.to_string())?;
        }
    }
}

/// What the agent's step reports about the call that ended it.
fn agent_metrics(
    completion: &crate::llm::Completion,
    policy: &crate::agent::Policy,
    provider: &str,
    prompt: &str,
    harness: &Option<crate::harness::Harness>,
) -> Value {
    let mut metrics = completion.as_event(provider, prompt);
    if let Some(object) = metrics.as_object_mut() {
        /* Which rules were in force. The definition's hash already covers the
        harness, but answering that from a run should not require fetching a
        definition and reading it. */
        if let Some(harness) = harness {
            object.insert("harness".into(), Value::String(harness.hash.clone()));
        }
        if let Some(cost) = policy.cost(completion.input_tokens, completion.output_tokens) {
            object.insert("cost".into(), json!(cost));
        }
    }
    metrics
}

/* ---------------------------------------------------- delegation boundaries

Actions no agent takes on its own, whatever the workflow says.

Read once per run rather than per step: they change at the speed a policy
changes, and re-reading them between every node would put a query on the hot
path to protect against a race nobody has.

A workflow cannot lower one. That is the entire point — the people who write
workflows are not the people who get to decide which actions need a person —
so this is checked before the node runs and there is no configuration that
opts out of it. */

/// One rule: a node type, and optionally a pattern over its configuration.
#[derive(Debug, Clone)]
pub struct Boundary {
    pub node_kind: String,
    pub matches: Option<regex::Regex>,
    pub reason: String,
}

impl Boundary {
    /// Whether this node is one of the things a person has to decide.
    fn covers(&self, node: &trazium_core::def::Node) -> bool {
        if self.node_kind != "*" && self.node_kind != node.kind {
            return false;
        }
        match &self.matches {
            None => true,
            /* Against the configuration as canonical JSON, so "any HTTP call
            whose url mentions payouts" is one rule rather than a rule per
            field somebody has to remember to add. */
            Some(pattern) => serde_json::to_string(&node.config)
                .map(|text| pattern.is_match(&text))
                .unwrap_or(false),
        }
    }
}

/// What this organisation says nothing decides alone.
///
/// A pattern that no longer compiles is dropped rather than fatal: it was
/// checked when it was written, and a boundary that cannot be read is a reason
/// to look at it rather than a reason to stop every run in the organisation.
async fn boundaries(pool: &PgPool, org_id: Uuid) -> Result<Vec<Boundary>, EngineError> {
    let mut tx = tenant_tx(pool, org_id).await?;
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT node_kind, matches, reason FROM delegation_boundaries WHERE removed_at IS NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(rows
        .into_iter()
        .filter_map(|(node_kind, matches, reason)| {
            let matches = match matches {
                None => None,
                Some(pattern) => Some(regex::Regex::new(&pattern).ok()?),
            };
            Some(Boundary {
                node_kind,
                matches,
                reason,
            })
        })
        .collect())
}

/// Where an agent was when somebody paused it.
///
/// Read back from `agent.paused`, and only the newest one — a run paused and
/// resumed three times continues from the third pause, not the first. Anything
/// unreadable is `None`: resuming from a corrupted transcript would be worse
/// than starting the loop again, and starting again is what the caller does.
struct Resumed {
    history: Vec<Value>,
    transcript: Vec<Value>,
    spent: i64,
    iteration: i64,
    last_input_tokens: i64,
}

async fn paused_loop(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    node: &str,
) -> Result<Option<Resumed>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row: Option<(Option<Value>, String)> = sqlx::query_as(
        "SELECT payload, payload_hash FROM events
         WHERE run_id = $1 AND node = $2 AND event_type = 'agent.paused'
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(run.id)
    .bind(node)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    let Some((inline, hash)) = row else {
        return Ok(None);
    };

    /* A conversation of any size spills to the store, and an agent's history
    is exactly the payload that will. The column is NULL then and the hash is
    its address there — which is inside the hashed event either way, so where
    the bytes live changes nothing about what the chain covers. */
    let payload = match inline {
        Some(payload) => payload,
        None => match store.get(&hash).await {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            /* Starting the loop again is the caller's fallback, and it is a
            better answer than resuming from a conversation we could not
            read. */
            Err(_) => return Ok(None),
        },
    };

    let list = |key: &str| -> Vec<Value> {
        payload
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let number = |key: &str| payload.get(key).and_then(Value::as_i64).unwrap_or(0);

    Ok(Some(Resumed {
        history: list("history"),
        transcript: list("transcript"),
        spent: number("tokens"),
        iteration: number("iteration"),
        last_input_tokens: number("last_input_tokens"),
    }))
}

/// The turns that are about to be dropped, in a paragraph.
///
/// Best effort on purpose. A summary that fails is a worse run, not a failed
/// one — the alternative is killing a run that was working because the
/// optional compression of its history did not come back, and the window
/// strategy is right there as a fallback that costs nothing.
///
/// It gets no tools. A summariser that could call things would be a second
/// agent nobody reviewed.
async fn summarise(
    node: &trazium_core::def::Node,
    history: &[Value],
    provider: &str,
    api_key: &str,
) -> Option<String> {
    let config = |key: &str| node.config.get(key).and_then(|v| v.as_str()).unwrap_or("");

    let transcript = serde_json::to_string(history).ok()?;
    let completion = crate::llm::complete(crate::llm::Call {
        provider,
        /* The agent's own model unless the definition names a cheaper one.
        Summarising is the kind of work a small model does well, and paying
        frontier prices to compress a transcript is how a cost control becomes
        a cost. */
        model: node
            .config
            .get("loop")
            .and_then(|l| l.get("context"))
            .and_then(|c| c.get("model"))
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| config("model")),
        base_url: Some(config("base_url")),
        api_key,
        system: Some(
            "You compress an agent's working transcript. Keep what a later turn \
             would need: decisions made, facts established, what has already been \
             tried and what it returned. Drop pleasantries and repetition. Write \
             prose, not JSON.",
        ),
        prompt: &format!("Summarise this transcript in under 400 words:\n{transcript}"),
        max_tokens: 800,
        temperature: Some(0.0),
        tools: &[],
        history: &[],
    })
    .await
    .ok()?;

    Some(completion.text).filter(|t| !t.trim().is_empty())
}

/// Whether a person has already decided this node, in this run.
///
/// A boundary parks once. Without this the run would come back from the
/// approval, meet the same boundary, and park again — a loop that looks like a
/// broken approval and is really a missing memory.
async fn approved_here(
    pool: &PgPool,
    run: &Run,
    node: &str,
    done: &BTreeSet<String>,
) -> Result<bool, EngineError> {
    if done.contains(node) {
        return Ok(true);
    }
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let decided: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
          WHERE run_id = $1 AND node = $2 AND event_type = 'approval.granted'",
    )
    .bind(run.id)
    .bind(node)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(decided > 0)
}

/// Park at a boundary: the same machinery as an `approval` node.
///
/// Deliberately the same. A person deciding whether an agent may wire money
/// should meet one kind of approval, not a second one that behaves almost the
/// same — and the evidence a regulator reads should have one shape.
async fn park_at_boundary(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    node: &trazium_core::def::Node,
    input: &Value,
    boundary: &Boundary,
) -> Result<(), EngineError> {
    let mut asking = node.clone();
    asking.config.insert(
        "question".into(),
        Value::String(format!(
            "`{}` is an action this organisation does not delegate: {}",
            node.id, boundary.reason
        )),
    );
    asking.config.insert(
        "summary".into(),
        Value::String(
            "This workflow did not ask for an approval here. The organisation did.".into(),
        ),
    );
    park(pool, store, run, &asking, input).await
}

/// Park a run at an approval: record the question, and stop.
///
/// The row in `approvals` is a projection — the truth is the
/// `approval.requested` event beside it — but an inbox that has to fold every
/// tenant's log to list what is waiting is an inbox nobody opens.
async fn park(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    node: &trazium_core::def::Node,
    input: &Value,
) -> Result<(), EngineError> {
    let text = |key: &str| {
        node.config
            .get(key)
            .and_then(|v| v.as_str())
            .map(|v| crate::llm::render(v, input))
    };
    let question = text("question").unwrap_or_else(|| "Approve this step?".into());
    let summary = text("summary").unwrap_or_default();

    /* The context this decision is about, hashed. A person approves what they
    were shown, and this is what proves what that was — the payload itself is
    the step's, in the chain, addressed by the same hash. */
    let context_hash = canon::hash(input)?;

    emit(
        pool,
        store,
        run,
        "approval.requested",
        Some(&node.id),
        json!({
            "question": question,
            "summary": summary,
            "context_hash": context_hash,
            "timeout_minutes": node.config.get("timeout_minutes").and_then(|v| v.as_i64()),
        }),
    )
    .await?;

    let mut tx = tenant_tx(pool, run.org_id).await?;
    let seq: i64 = sqlx::query_scalar("SELECT coalesce(max(seq), 0) FROM events WHERE run_id = $1")
        .bind(run.id)
        .fetch_one(&mut *tx)
        .await?;

    sqlx::query(
        "INSERT INTO approvals
             (org_id, run_id, seq, workflow_slug, env_slug, node, question, summary)
         SELECT $1, $2, $3, r.workflow_slug, r.env_slug, $4, $5, $6
           FROM runs r WHERE r.id = $2
         ON CONFLICT (org_id, run_id, seq) DO NOTHING",
    )
    .bind(run.org_id)
    .bind(run.id)
    .bind(seq)
    .bind(&node.id)
    .bind(&question)
    .bind(&summary)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    set_state(pool, run, State::WaitingApproval).await?;

    /* Tell somebody. Best effort and after the record: an approval that is in
    the log and the inbox is a decision waiting to be made whether or not a
    mail provider was reachable. */
    if let Some(to) = node.config.get("notify").and_then(|v| v.as_str()) {
        crate::notify::approval_email(run.org_id, run.id, seq, to, &question, &summary).await;
    }

    Ok(())
}

/// The decision on this node, if somebody has made one.
///
/// `(branch, actor, comment)` — the branch being `granted`, `denied` or
/// `timeout`, which is what the definition's edges are labelled with.
async fn decision_of(
    pool: &PgPool,
    run: &Run,
    node: &str,
) -> Result<Option<(String, String, String)>, EngineError> {
    let mut tx = tenant_tx(pool, run.org_id).await?;
    let row = sqlx::query(
        "SELECT decision, decided_by, reason FROM approvals
          WHERE run_id = $1 AND node = $2 AND decided_at IS NOT NULL
          ORDER BY seq DESC LIMIT 1",
    )
    .bind(run.id)
    .bind(node)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(row.map(|r| {
        (
            r.get::<Option<String>, _>("decision")
                .unwrap_or_else(|| "denied".into()),
            r.get::<Option<String>, _>("decided_by")
                .unwrap_or_else(|| "unknown".into()),
            r.get::<Option<String>, _>("reason").unwrap_or_default(),
        )
    }))
}

/// A node with its `{{secrets.*}}` references replaced by their values.
///
/// Resolved immediately before the node runs and dropped when the step ends,
/// which is the whole of "the value only exists in the clear in memory during
/// the node that uses it". The definition in the log still says
/// `{{secrets.slack_token}}` — this clone never reaches an event.
async fn materialise(
    pool: &PgPool,
    run: &Run,
    node: &trazium_core::def::Node,
) -> Result<(trazium_core::def::Node, crate::secrets::Redactor), String> {
    let wanted: std::collections::BTreeSet<String> = node
        .config
        .values()
        .flat_map(|v| match v {
            Value::String(s) => crate::secrets::names_in(s),
            _ => Vec::new(),
        })
        .chain(node.config.values().flat_map(|v| match v {
            Value::String(_) => Vec::new(),
            other => crate::secrets::names_in(&other.to_string()),
        }))
        .collect();

    let mut resolved = node.clone();
    let mut redactor = crate::secrets::Redactor::default();
    if wanted.is_empty() {
        return Ok((resolved, redactor));
    }

    let mut values = std::collections::BTreeMap::new();
    let mut tx = tenant_tx(pool, run.org_id)
        .await
        .map_err(|e| e.to_string())?;
    for name in &wanted {
        let value = crate::secrets::resolve(&mut tx, run.org_id, name, &run.env)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("no secret `{name}` in `{}`", run.env))?;
        redactor.remember(&value);
        values.insert(name.clone(), value);
    }
    tx.commit().await.map_err(|e| e.to_string())?;

    for value in resolved.config.values_mut() {
        substitute(value, &values);
    }
    Ok((resolved, redactor))
}

fn substitute(value: &mut Value, values: &std::collections::BTreeMap<String, String>) {
    match value {
        Value::String(s) => {
            for (name, secret) in values {
                for form in [
                    format!("{{{{secrets.{name}}}}}"),
                    format!("{{{{ secrets.{name} }}}}"),
                ] {
                    if s.contains(&form) {
                        *s = s.replace(&form, secret);
                    }
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| substitute(i, values)),
        Value::Object(map) => map.values_mut().for_each(|v| substitute(v, values)),
        _ => {}
    }
}

/// `emit`, with anything this step resolved masked out first.
///
/// The log is append-only: a value that reaches it cannot be taken back, so the
/// masking happens before the payload is hashed rather than in whatever reads
/// it later.
async fn emit_redacted(
    pool: &PgPool,
    store: &PayloadStore,
    run: &Run,
    event_type: &str,
    node: Option<&str>,
    payload: Value,
    redactor: &crate::secrets::Redactor,
) -> Result<(), EngineError> {
    emit(pool, store, run, event_type, node, redactor.apply(&payload)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use trazium_core::def::Definition;

    const BRANCHING: &str = r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook
  - id: route
    type: logic.branch
    config: { on: decision }
  - id: pass
    type: validate.assert
    config: { path: decision, equals: advance }
  - id: hold
    type: logic.merge
  - id: done
    type: logic.merge
edges:
  - { from: inbound, to: route }
  - { from: route, to: pass, when: advance }
  - { from: route, to: hold }
  - { from: pass, to: done }
  - { from: hold, to: done }
"#;

    #[test]
    fn a_branch_takes_the_edge_its_value_names() {
        let def = Definition::parse(BRANCHING).expect("valid");

        assert_eq!(
            next_node(&def, "route", Some("advance")).unwrap(),
            Some("pass".into())
        );

        // Anything the labels do not cover falls to the unlabelled edge.
        assert_eq!(
            next_node(&def, "route", Some("reject")).unwrap(),
            Some("hold".into())
        );

        // A node with one plain edge does not consult anything.
        assert_eq!(
            next_node(&def, "inbound", None).unwrap(),
            Some("route".into())
        );

        // And the last node ends the run.
        assert_eq!(next_node(&def, "done", None).unwrap(), None);
    }

    #[test]
    fn a_branch_with_nowhere_to_go_is_the_definitions_fault() {
        let def = Definition::parse(
            r#"
version: 1
name: dead end
nodes:
  - id: t
    type: trigger.manual
  - id: b
    type: logic.branch
    config: { on: x }
  - id: a
    type: logic.merge
  - id: c
    type: logic.merge
edges:
  - { from: t, to: b }
  - { from: b, to: a, when: yes }
  - { from: b, to: c, when: no }
"#,
        )
        .expect("valid");

        let err = next_node(&def, "b", Some("maybe")).unwrap_err();
        assert!(err.to_string().contains("no default"), "{err}");
    }

    /// The pure nodes, without a database — which is the point of them being
    /// pure.
    fn pure(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
        run_pure(node, input).expect("this node is pure")
    }

    #[test]
    fn nodes_do_what_they_say() {
        let def = Definition::parse(BRANCHING).expect("valid");
        let node = |id: &str| def.nodes.iter().find(|n| n.id == id).expect("node").clone();

        // A trigger hands on whatever started the run.
        let input = json!({ "decision": "advance", "candidate": "ada" });
        assert_eq!(pure(&node("inbound"), &input).unwrap().output, input);

        /* A branch names the edge and passes its input straight on: the node
        after it reads what came in, not a wrapper describing the routing. */
        let routed = pure(&node("route"), &input).unwrap();
        assert_eq!(routed.branch.as_deref(), Some("advance"));
        assert_eq!(routed.output, input);

        // An assertion passes what it was given, or says exactly what was off.
        assert_eq!(pure(&node("pass"), &input).unwrap().output, input);
        let wrong = json!({ "decision": "reject" });
        let err = pure(&node("pass"), &wrong).unwrap_err();
        assert!(err.contains("expected"), "{err}");

        // A node with an effect is not pure, and does not pretend to be.
        let mut effectful = node("hold");
        effectful.kind = "model.llm".into();
        assert!(run_pure(&effectful, &input).is_none());

        // And a kind this build cannot run at all is neither.
        let mut unsupported = node("hold");
        unsupported.kind = "connection.http".into();
        assert!(run_pure(&unsupported, &input).is_none());
    }

    #[test]
    fn a_path_that_is_not_there_is_null_rather_than_an_error() {
        let value = json!({ "a": { "b": "c" } });
        assert_eq!(at(&value, "a.b"), "c");
        assert_eq!(*at(&value, "a.z"), Value::Null);
        assert_eq!(*at(&value, "nothing.at.all"), Value::Null);
        assert_eq!(scalar(&json!(3)), "3");
        assert_eq!(scalar(&Value::Null), "");
    }
}
