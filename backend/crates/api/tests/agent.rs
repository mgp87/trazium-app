//! An agent that reaches for a tool, gets an answer, and finishes.
//!
//!   1. a three-hop task: ask, call a tool, call another, answer;
//!   2. every turn is an `agent.decision` event naming the tool and hashing its
//!      arguments, so "why did it call that?" is answerable by somebody who was
//!      not there;
//!   3. a budget that runs out stops the run cleanly, with a sentence saying
//!      which bound was reached;
//!   4. the tools are the nodes the agent points at, and a model asking for
//!      anything else is refused;
//!   5. the harness (F-150): a tool outside the allowlist is refused by name,
//!      and a bad argument is refused *before* the tool runs — proved by the
//!      tool leaving no step behind, not by reading a message;
//!   6. the loop (F-151): twenty iterations whose context does not grow
//!      without bound, and a run that ends because its output satisfied a
//!      schema rather than because the model went quiet;
//!   7. the brake (F-152): a person stopping an agent mid-loop, and the run
//!      carrying on from exactly where it was when they let it go.
//!
//! The model is a real HTTP server that plays a scripted agent: two tool calls,
//! then an answer. Scripted rather than random, because what is being tested is
//! the loop — the history it accumulates, the events it writes, the bounds it
//! honours — not whether a model is clever.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Json as AxumJson, Router,
    body::Body,
    extract::Request as AxumRequest,
    http::{Request, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_agent_test";
const KEY: &str = "sk-test-agent";

fn definition(base: &str, budget: i64) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: agent
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      prompt: "Should we advance {{{{ candidate.name }}}}?"
      max_iterations: 5
      budget_tokens: {budget}
  - id: lookup
    type: logic.merge
    config:
      description: Look up a candidate's record
      input_schema:
        type: object
        properties:
          name: {{ type: string }}
  - id: rubric
    type: logic.merge
    config:
      description: Fetch the scoring rubric
edges:
  - {{ from: inbound, to: agent }}
  - {{ from: agent, to: lookup }}
  - {{ from: agent, to: rubric }}
"#
    )
}

#[tokio::test]
async fn an_agent_reaches_for_its_tools_and_every_turn_is_evidence() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    let model = scripted_model().await;
    /* The fake provider lives on 127.0.0.1, which the engine refuses by
    default — a `base_url` pointing inside our own network is how a definition
    would ask the engine to fetch a metadata endpoint (F-072). A deployment
    with the model next door says so explicitly, and so does this test. */
    unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };

    unsafe {
        std::env::set_var(
            "TRAZIUM_MASTER_KEY",
            trazium_core::crypto::generate_master_key(),
        );
    }

    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));
    let owner_url = format!("{authority}/{TEST_DB}");
    let app_url = format!("postgres://trazium_app:trazium_app@{host}/{TEST_DB}");

    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!("DROP DATABASE IF EXISTS {TEST_DB} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {TEST_DB}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;
    api::db::migrate(&owner_url).await.expect("migrations");

    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','agent') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'screening', 'Screening', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    let key = seed_key(&owner, org, &["read", "write", "deploy", "admin"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-agent-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    let (status, body) = call(
        &app,
        "POST",
        "/v1/credentials",
        &key,
        Some(&json!({
            "name": "model_key", "provider": "anthropic", "env": "prod",
            "value": KEY, "skipValidation": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // -------------------------------------------- 1 & 2. three hops, recorded
    let run = deploy_and_run(&app, &key, &definition(&model, 100_000)).await;
    assert_eq!(run["state"], "completed", "{run}");

    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let decisions: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "agent.decision")
        .collect();

    assert_eq!(
        decisions.len(),
        3,
        "two tool calls and the answer, one event each: {decisions:?}"
    );
    assert_eq!(decisions[0]["payload"]["tool"], "lookup");
    assert_eq!(decisions[0]["payload"]["iteration"], 1);
    assert!(
        decisions[0]["payload"]["rationale"]
            .as_str()
            .unwrap_or_default()
            .contains("record"),
        "what it said on the way to deciding: {:?}",
        decisions[0]
    );
    assert_eq!(
        decisions[0]["payload"]["args_hash"].as_str().map(str::len),
        Some(64),
        "arguments are hashed, not written: they carry a customer's data"
    );

    assert_eq!(decisions[1]["payload"]["tool"], "rubric");
    assert!(
        decisions[2]["payload"]["tool"].is_null(),
        "the last turn answers rather than reaching: {:?}",
        decisions[2]
    );

    /* Spend only goes up, and the last event says what the whole thing cost —
    which is the number a customer is billed for. */
    let spent: Vec<i64> = decisions
        .iter()
        .filter_map(|d| d["payload"]["tokens_spent"].as_i64())
        .collect();
    assert!(spent.windows(2).all(|w| w[1] > w[0]), "{spent:?}");

    let step = events
        .iter()
        .find(|e| e["type"] == "step.completed" && e["node"] == "agent")
        .expect("the agent step");
    assert_eq!(step["payload"]["output"]["iterations"], 3);
    assert_eq!(
        step["payload"]["output"]["transcript"]
            .as_array()
            .map(Vec::len),
        Some(3),
        "the whole conversation is in the step, not only its summary"
    );
    assert!(
        step["payload"]["output"]["answer"]
            .as_str()
            .unwrap_or_default()
            .contains("advance"),
        "{step}"
    );

    // ------------------------------------------------------- 3. the budget
    /* Ten tokens: the first turn already costs more, so the loop stops at the
    second check rather than running to its iteration limit. */
    let run = deploy_and_run(&app, &key, &definition(&model, 10)).await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = failure(&app, &key, run["id"].as_str().unwrap()).await;
    assert!(
        why.contains("budget is 10"),
        "a budget that runs out says so, and says what it was: {why}"
    );
    assert!(
        why.contains("turns recorded"),
        "and how far it got before stopping: {why}"
    );

    // ------------------------------------------------------- 4. the harness
    /* The rules are in the definition, so this is a deploy like any other and
    the model is the same kind of scripted offender: it reaches for a tool it
    is not allowed, then calls one it is allowed with an argument the harness
    refuses, then answers. */
    let offender = scripted_offender().await;
    let run = deploy_and_run(&app, &key, &harnessed(&offender)).await;
    let id = run["id"].as_str().expect("an id").to_string();
    let events = events_of(&app, &key, &id).await;

    let violations: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "harness.violation")
        .collect();
    assert_eq!(
        violations.len(),
        2,
        "both refusals are events: {violations:?}"
    );

    assert_eq!(violations[0]["payload"]["rule"], "tool.not_allowed");
    assert_eq!(violations[0]["payload"]["tool"], "wire");
    assert!(
        violations[0]["payload"]["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("refund"),
        "the refusal names what it may use instead: {}",
        violations[0]["payload"]["detail"]
    );

    assert_eq!(violations[1]["payload"]["rule"], "arguments.invalid");
    assert_eq!(violations[1]["payload"]["tool"], "refund");
    assert_eq!(violations[1]["payload"]["action"], "block");

    /* The claim the whole feature rests on, and the only way to prove it is
    the absence of a step: `refund` was asked for and never ran, so nothing
    downstream of it happened either. A message saying "refused" would be
    consistent with a refund that already went out. */
    assert!(
        !events
            .iter()
            .any(|e| e["type"] == "step.completed" && e["node"] == "refund"),
        "the tool never ran: {:?}",
        events
            .iter()
            .filter(|e| e["type"] == "step.completed")
            .map(|e| e["node"].clone())
            .collect::<Vec<_>>()
    );

    /* Blocked, not killed: the model was told and got to finish. A harness
    that ends the run on every malformed argument teaches people to switch it
    off. */
    assert_eq!(run["state"], "completed", "{run}");

    /* Which rules were in force, answerable without fetching a definition. It
    rides on the call's own event, which is where the rest of a model call's
    metrics already are. */
    let called = events
        .iter()
        .rfind(|e| e["type"] == "llm.called" && e["node"] == "agent")
        .expect("the agent's model call");
    let pinned = called["payload"]["harness"]
        .as_str()
        .expect("the harness hash rides with the call");
    assert_eq!(pinned.len(), 64, "a blake3 hash: {pinned}");
    assert_eq!(
        violations[0]["payload"]["harness"], pinned,
        "and it is the same harness that refused"
    );

    // --------------------------------------------------------- 5. the loop
    /* Twenty turns against a model that reports a context growing with the
    conversation. Without compaction this ends in a provider error; with it,
    the reported context comes back down every time and the run finishes. */
    let long = growing_model().await;
    let run = deploy_and_run(&app, &key, &long_running(&long)).await;
    let id = run["id"].as_str().expect("an id").to_string();
    let events = events_of(&app, &key, &id).await;

    let iterations: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "agent.iteration")
        .collect();
    assert!(
        iterations.len() >= 20,
        "twenty turns ran: {}",
        iterations.len()
    );

    /* The claim the feature makes. Every turn reports what the provider said
    its input cost, and no turn goes far past the ceiling — which it would,
    monotonically, if nothing were dropped. */
    let contexts: Vec<i64> = iterations
        .iter()
        .filter_map(|e| e["payload"]["context_tokens"].as_i64())
        .collect();
    let peak = contexts.iter().copied().max().unwrap_or_default();
    assert!(
        peak < 12_000,
        "the context stayed bounded; it peaked at {peak} against a ceiling of 6000: {contexts:?}"
    );
    assert!(
        contexts.windows(2).any(|w| w[1] < w[0]),
        "and it came back down rather than only ever growing: {contexts:?}"
    );

    let compactions: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "agent.context_compacted")
        .collect();
    assert!(
        compactions.len() >= 2,
        "compaction is in the log, with its reason: {compactions:?}"
    );
    assert_eq!(compactions[0]["payload"]["strategy"], "window");
    assert!(
        compactions[0]["payload"]["messages_dropped"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );

    // Telemetry per turn, while the run is still going.
    assert!(iterations[0]["payload"]["latency_ms"].is_number());
    assert!(
        iterations[0]["payload"]["cost"].is_null(),
        "no price catalogue in this build, so no cost unless the definition gives a rate"
    );

    // ---------------------------------------------- 6. done is a claim
    /* The model goes quiet on the second turn with an answer that does not
    match the schema; it is sent back, and the third turn produces one that
    does. "The model stopped asking for tools" is a fact about the model, not
    about the task. */
    let claiming = claiming_model().await;
    let run = deploy_and_run(&app, &key, &with_done_when(&claiming)).await;
    let id = run["id"].as_str().expect("an id").to_string();
    let events = events_of(&app, &key, &id).await;

    assert_eq!(run["state"], "completed", "{run}");
    let satisfied = events
        .iter()
        .find(|e| e["type"] == "agent.satisfied")
        .expect("the run recorded why it stopped");
    assert_eq!(
        satisfied["payload"]["output"]["decision"], "advance",
        "and the output that satisfied it, not just that something did"
    );
    assert!(
        events
            .iter()
            .filter(|e| e["type"] == "agent.decision")
            .count()
            >= 3,
        "the unsatisfying answer cost a turn rather than ending the run"
    );

    // -------------------------------------------------------- 7. the brake
    /* A person stops an agent that is mid-loop. Each turn of this model takes
    long enough that the run is genuinely in flight when the button is pressed
    — which is the only way to measure what the checkpoint is worth. */
    let patient = slow_model().await;
    let id = deploy_and_start(&app, &key, &long_running(&patient)).await;

    // Let it get a few turns in, so this is an interruption and not a refusal.
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;

    let asked_at = std::time::Instant::now();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{id}/pause"),
        &key,
        Some(&json!({ "reason": "spending more than it should" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    /* The claim: a stop lands at the next checkpoint, not at the end of the
    loop. Between iterations rather than between steps, because one agent step
    is the whole loop and waiting for it would be waiting for the thing you are
    trying to stop. */
    let mut landed = None;
    while asked_at.elapsed() < std::time::Duration::from_secs(2) {
        let (_, run) = call(&app, "GET", &format!("/v1/runs/{id}"), &key, None).await;
        if run["state"] == "paused" {
            landed = Some(asked_at.elapsed());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let landed = landed.unwrap_or_else(|| {
        panic!("the run did not stop within two seconds of being asked");
    });
    assert!(landed < std::time::Duration::from_secs(2), "{landed:?}");

    let events = events_of(&app, &key, &id).await;
    let paused = events
        .iter()
        .find(|e| e["type"] == "agent.paused")
        .expect("the agent recorded that it was stopped mid-loop, not between steps");
    assert_eq!(
        paused["payload"]["reason"], "spending more than it should",
        "the reason is in the chain: an intervention nobody explained is not evidence"
    );
    assert!(
        !paused["payload"]["actor"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "and so is who did it: {paused}"
    );

    /* The conversation went with it, which is what makes a resume a
    continuation rather than a second run calling every tool again. */
    let carried = paused["payload"]["iteration"].as_i64().unwrap_or(0);
    assert!(carried > 0, "it had done work before it stopped: {paused}");

    let turns_before = events
        .iter()
        .filter(|e| e["type"] == "agent.decision")
        .count();

    /* Resuming needs no reason: letting work carry on requires no defence. */
    let (status, resumed) = call(
        &app,
        "POST",
        &format!("/v1/runs/{id}/resume"),
        &key,
        Some(&json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resumed}");
    assert_eq!(resumed["state"], "pending", "back in the queue");

    let ended = await_end(&app, &key, &id).await;
    let events = events_of(&app, &key, &id).await;

    /* It carried on rather than starting again. The iteration counter is the
    proof: a fresh loop would have begun at 1, and the tools it had already
    called would have been called a second time. */
    let after: Vec<i64> = events
        .iter()
        .filter(|e| e["type"] == "agent.decision")
        .filter_map(|e| e["payload"]["iteration"].as_i64())
        .collect();
    assert!(
        after.len() > turns_before,
        "it did more work after being let go: {after:?}"
    );
    assert_eq!(
        after,
        (1..=after.len() as i64).collect::<Vec<_>>(),
        "and the turns continue rather than restarting: {after:?}"
    );

    /* Both asks stay in the chain. Who stopped this and who let it go again is
    a question the log answers, not one that depends on somebody remembering. */
    let asks: Vec<&str> = events
        .iter()
        .filter_map(|e| e["type"].as_str())
        .filter(|t| t.starts_with("run.pause") || t.starts_with("run.resume"))
        .collect();
    assert_eq!(
        asks,
        vec!["run.pause_requested", "run.paused", "run.resume_requested"]
    );

    // And a run that is not paused has nothing to resume.
    let (refused, why) = call(
        &app,
        "POST",
        &format!("/v1/runs/{id}/resume"),
        &key,
        Some(&json!({})),
    )
    .await;
    assert_eq!(refused, StatusCode::BAD_REQUEST, "{ended} {why}");

    owner.close().await;
}

/// Never finishes on its own, and takes its time. What a person is for.
async fn slow_model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let app = Router::new().route(
        "/v1/messages",
        post(|req: AxumRequest| async move {
            let _ = axum::body::to_bytes(req.into_body(), 1 << 20).await;
            /* Slow enough that the run is genuinely in flight when somebody
            presses the button, and fast enough that the checkpoint's two
            seconds is a real bound rather than a formality. */
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            (
                StatusCode::OK,
                AxumJson(json!({
                    "content": [
                        { "type": "text", "text": "Still going." },
                        { "type": "tool_use", "id": "u", "name": "step", "input": {} },
                    ],
                    "model": "claude-sonnet-4-5-20260101",
                    "usage": { "input_tokens": 40, "output_tokens": 10 },
                })),
            )
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

/// Twenty tool calls, and a context that grows with the conversation.
fn long_running(base: &str) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: agent
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      prompt: "Work through this."
      max_iterations: 30
      budget_tokens: 0
      loop:
        context:
          strategy: window
          max_input_tokens: 6000
          keep_turns: 2
  - id: step
    type: logic.merge
    config:
      description: Do one unit of work
edges:
  - {{ from: inbound, to: agent }}
  - {{ from: agent, to: step }}
"#
    )
}

/// A model whose reported input grows with the history it is sent.
///
/// Which is what really happens, and the only way to test compaction honestly:
/// a fixed number would pass whether or not anything was dropped.
async fn growing_model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let turns = Arc::new(AtomicUsize::new(0));

    let app = Router::new().route(
        "/v1/messages",
        post(move |req: AxumRequest| {
            let turns = turns.clone();
            async move {
                let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap_or_default();
                let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let messages = sent["messages"].as_array().map(Vec::len).unwrap_or(0);

                let turn = turns.fetch_add(1, Ordering::SeqCst);
                let content = if turn < 20 {
                    json!([
                        { "type": "text", "text": "Another unit." },
                        { "type": "tool_use", "id": format!("u{turn}"), "name": "step",
                          "input": {} },
                    ])
                } else {
                    json!([{ "type": "text", "text": "Finished." }])
                };

                (
                    StatusCode::OK,
                    AxumJson(json!({
                        "content": content,
                        "model": "claude-sonnet-4-5-20260101",
                        // The context is the conversation, which is the point.
                        "usage": { "input_tokens": 800 * messages.max(1), "output_tokens": 10 },
                    })),
                )
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

/// A workflow that says what finished looks like.
fn with_done_when(base: &str) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: agent
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      prompt: "Decide."
      max_iterations: 6
      loop:
        done_when:
          schema:
            type: object
            required: [decision]
            properties:
              decision:
                type: string
                enum: [advance, reject]
  - id: step
    type: logic.merge
    config:
      description: Do one unit of work
edges:
  - {{ from: inbound, to: agent }}
  - {{ from: agent, to: step }}
"#
    )
}

/// Works, then claims to be done without being done, then actually is.
async fn claiming_model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let turns = Arc::new(AtomicUsize::new(0));

    let app = Router::new().route(
        "/v1/messages",
        post(move |req: AxumRequest| {
            let turns = turns.clone();
            async move {
                let _ = axum::body::to_bytes(req.into_body(), 1 << 20).await;
                let content = match turns.fetch_add(1, Ordering::SeqCst) {
                    0 => json!([
                        { "type": "text", "text": "Let me check." },
                        { "type": "tool_use", "id": "u1", "name": "step", "input": {} },
                    ]),
                    // Quiet, but not finished. Without a schema this would end the run.
                    1 => json!([{ "type": "text", "text": "All done, I think!" }]),
                    _ => json!([{
                        "type": "text",
                        "text": r#"Final: {"decision": "advance"}"#,
                    }]),
                };

                (
                    StatusCode::OK,
                    AxumJson(json!({
                        "content": content,
                        "model": "claude-sonnet-4-5-20260101",
                        "usage": { "input_tokens": 30, "output_tokens": 12 },
                    })),
                )
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

/// The same workflow with rules: a refund tool bounded to sensible amounts, a
/// wire tool drawn on the canvas and deliberately left off the allowlist.
fn harnessed(base: &str) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: agent
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      prompt: "Refund this order"
      max_iterations: 5
      harness:
        on_violation: block
        tools:
          refund:
            args_schema:
              type: object
              required: [amount]
              properties:
                amount:
                  type: integer
                  minimum: 1
                  maximum: 5000
  - id: refund
    type: logic.merge
    config:
      description: Refund an order
  - id: wire
    type: logic.merge
    config:
      description: Send a bank transfer
edges:
  - {{ from: inbound, to: agent }}
  - {{ from: agent, to: refund }}
  - {{ from: agent, to: wire }}
"#
    )
}

/// A model that does the two things a harness exists to stop, then gives up.
async fn scripted_offender() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let turns = Arc::new(AtomicUsize::new(0));

    let app = Router::new().route(
        "/v1/messages",
        post(move |req: AxumRequest| {
            let turns = turns.clone();
            async move {
                let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap_or_default();
                let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

                /* Defence in depth, and worth asserting: a tool the harness
                does not allow is never described to the model in the first
                place. The check before every call is still what enforces it —
                a model can name a tool nobody offered, which is exactly what
                the first turn below does. */
                let offered: Vec<String> = sent["tools"]
                    .as_array()
                    .map(|ts| {
                        ts.iter()
                            .filter_map(|t| t["name"].as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                assert_eq!(offered, vec!["refund"], "`wire` is not even offered");

                let content = match turns.fetch_add(1, Ordering::SeqCst) {
                    0 => json!([
                        { "type": "text", "text": "A transfer would be quicker." },
                        { "type": "tool_use", "id": "u1", "name": "wire",
                          "input": { "iban": "DE00" } },
                    ]),
                    1 => json!([
                        { "type": "text", "text": "Refunding, generously." },
                        { "type": "tool_use", "id": "u2", "name": "refund",
                          "input": { "amount": -1 } },
                    ]),
                    _ => json!([
                        { "type": "text", "text": "I could not complete the refund." },
                    ]),
                };

                (
                    StatusCode::OK,
                    AxumJson(json!({
                        "content": content,
                        "model": "claude-sonnet-4-5-20260101",
                        "usage": { "input_tokens": 30, "output_tokens": 12 },
                    })),
                )
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

/// A model that plays the same agent every time: look the candidate up, fetch
/// the rubric, answer. Scripted per conversation length, because what is under
/// test is the loop rather than the model.
async fn scripted_model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let turns = Arc::new(AtomicUsize::new(0));

    let app = Router::new().route(
        "/v1/messages",
        post(move |req: AxumRequest| {
            let turns = turns.clone();
            async move {
                if req.headers().get("x-api-key").and_then(|v| v.to_str().ok()) != Some(KEY) {
                    return (
                        StatusCode::UNAUTHORIZED,
                        AxumJson(json!({ "error": "who are you" })),
                    );
                }

                let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap_or_default();
                let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

                /* The tools the engine offered. A model cannot ask for what it
                was not given, and asserting that here is how the test knows
                the definition's edges reached the provider. */
                let offered: Vec<String> = sent["tools"]
                    .as_array()
                    .map(|ts| {
                        ts.iter()
                            .filter_map(|t| t["name"].as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                assert_eq!(offered, vec!["lookup", "rubric"], "the agent's own edges");

                let content = match turns.fetch_add(1, Ordering::SeqCst) % 3 {
                    0 => json!([
                        { "type": "text", "text": "I should read her record first." },
                        { "type": "tool_use", "id": "u1", "name": "lookup",
                          "input": { "name": "Ada" } },
                    ]),
                    1 => json!([
                        { "type": "text", "text": "Now the rubric." },
                        { "type": "tool_use", "id": "u2", "name": "rubric", "input": {} },
                    ]),
                    _ => json!([
                        { "type": "text", "text": "She scores 91; advance her." },
                    ]),
                };

                (
                    StatusCode::OK,
                    AxumJson(json!({
                        "content": content,
                        "model": "claude-sonnet-4-5-20260101",
                        "usage": { "input_tokens": 30, "output_tokens": 12 },
                    })),
                )
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

async fn deploy_and_run(app: &Router, key: &str, definition: &str) -> Value {
    let (status, body) = call(
        app,
        "POST",
        "/v1/definitions",
        key,
        Some(&json!(definition)),
    )
    .await;
    assert!(
        status == StatusCode::CREATED || status == StatusCode::OK,
        "{body}"
    );
    let hash = body["defHash"].as_str().expect("hash").to_string();
    call(
        app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        key,
        Some(&json!({ "defHash": hash })),
    )
    .await;

    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({
            "workflow": "screening",
            "input": { "candidate": { "name": "Ada" } },
        })),
    )
    .await;

    let id = run["id"].as_str().expect("id").to_string();
    await_end(app, key, &id).await
}

/// Deploy and start, without waiting for it to finish.
///
/// What a person interrupting a run needs: the run has to still be running
/// when they press the button.
async fn deploy_and_start(app: &Router, key: &str, definition: &str) -> String {
    let (status, body) = call(
        app,
        "POST",
        "/v1/definitions",
        key,
        Some(&json!(definition)),
    )
    .await;
    assert!(
        status == StatusCode::CREATED || status == StatusCode::OK,
        "{body}"
    );
    let hash = body["defHash"].as_str().expect("hash").to_string();
    call(
        app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        key,
        Some(&json!({ "defHash": hash })),
    )
    .await;

    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({
            "workflow": "screening",
            "input": { "candidate": { "name": "Ada" } },
        })),
    )
    .await;
    run["id"].as_str().expect("id").to_string()
}

async fn await_end(app: &Router, key: &str, id: &str) -> Value {
    for _ in 0..400 {
        let (_, run) = call(app, "GET", &format!("/v1/runs/{id}"), key, None).await;
        if matches!(
            run["state"].as_str(),
            Some("completed" | "failed" | "cancelled")
        ) {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("run {id} never finished");
}

async fn failure(app: &Router, key: &str, id: &str) -> String {
    events_of(app, key, id)
        .await
        .into_iter()
        .find(|e| e["type"] == "step.failed" || e["type"] == "run.failed")
        .map(|e| {
            e["payload"]["error"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .unwrap_or_default()
}

async fn events_of(app: &Router, key: &str, id: &str) -> Vec<Value> {
    let (_, body) = call(
        app,
        "GET",
        &format!("/v1/runs/{id}/events?limit=500"),
        key,
        None,
    )
    .await;
    body["events"].as_array().cloned().unwrap_or_default()
}

fn router(pool: &PgPool, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads,
        workos: api::workos::Workos::from_env(),
    })
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = match body {
        Some(Value::String(yaml)) => req
            .header("content-type", "application/yaml")
            .body(Body::from(yaml.clone())),
        Some(json) => req
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
        None => req.body(Body::empty()),
    }
    .expect("request");

    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_key(owner: &PgPool, org: Uuid, scopes: &[&str]) -> String {
    let minted = mint("api");
    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1, 'test', $2, $3, $4::text[]::token_scope[], 'test')",
    )
    .bind(org)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .bind(scopes)
    .execute(owner)
    .await
    .expect("insert token");
    minted.secret
}
