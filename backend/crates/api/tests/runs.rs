//! What the engine promises, against a real Postgres.
//!
//!   1. a five-node workflow with a branch runs, end to end, and takes the
//!      edge its value names;
//!   2. a run that was interrupted continues from the first step that never
//!      completed — nothing is replayed, so nothing happens twice;
//!   3. a run records the version it executed, not the pointer it followed;
//!   4. cancellation is cooperative and carries the actor who asked;
//!   5. the chain a run leaves behind verifies.
//!
//! The "interrupted" case is the one worth reading. It does not kill a
//! process — it starts a run against a definition whose third node this build
//! cannot execute, which leaves the run failed with two steps done, then
//! executes the same run again against a definition it *can* finish. That is
//! the same situation a `kill -9` produces (a chain that stops mid-run) without
//! a test that has to fork.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::{def::Definition, payload::PayloadStore};
use trazium_runtime::engine::{self, State};
use uuid::Uuid;

const TEST_DB: &str = "trazium_runs_test";

/// Five nodes and a branch, which is what the DoD asks for.
const SCREENING: &str = r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook
    config: { path: /hooks/screening }
  - id: route
    type: logic.branch
    config: { on: decision }
  - id: advance
    type: validate.assert
    config: { path: decision, equals: advance }
  - id: hold
    type: logic.merge
  - id: recorded
    type: logic.merge
edges:
  - { from: inbound, to: route }
  - { from: route, to: advance, when: advance }
  - { from: route, to: hold }
  - { from: advance, to: recorded }
  - { from: hold, to: recorded }
"#;

#[tokio::test]
async fn a_workflow_runs_resumes_and_stops_when_asked() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','runs-a') RETURNING id")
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
    let key = seed_key(&owner, org, &["read", "write", "deploy"]).await;
    let admin = seed_key(&owner, org, &["read", "write", "deploy", "admin"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-runs-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());

    /* The workers, as `main` starts them. Two, so the test is exercising a
    claim that several of them compete for rather than a queue with one
    reader. */
    trazium_runtime::queue::start(&pool, &store, 2);

    // ---------------------------------------------- push it and make it live
    let (status, body) = call(&app, "POST", "/v1/definitions", &key, Some(SCREENING)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let def_hash = body["defHash"].as_str().expect("hash").to_string();

    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        &key,
        Some(&json!({ "defHash": def_hash }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // ------------------------------------------------------- 1. it runs
    let (status, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "screening", "input": { "decision": "advance" } }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let run_id = body["id"].as_str().expect("a run id").to_string();
    assert_eq!(
        body["defHash"], def_hash,
        "a run pins the version it executes, not the pointer it followed"
    );

    let run = settle(&app, &key, &run_id).await;
    assert_eq!(run["state"], "completed", "{run}");
    assert_eq!(
        run["steps"], 4,
        "trigger, branch, assert, merge — hold is not on this path"
    );
    assert!(
        run["durationMs"].as_i64().is_some(),
        "a finished run has a duration"
    );

    // The path it took is in the log, not in a status field.
    let events = events_of(&app, &key, &run_id).await;
    let visited: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        visited,
        vec!["inbound", "route", "advance", "recorded"],
        "the branch took the edge its value named, and `hold` was never entered"
    );

    // ------------------------------------------- the other side of the branch
    let (_, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "screening", "input": { "decision": "reject" } }).to_string()),
    )
    .await;
    let rejected = settle(&app, &key, body["id"].as_str().expect("id")).await;
    assert_eq!(rejected["state"], "completed");
    let events = events_of(&app, &key, rejected["id"].as_str().unwrap()).await;
    let visited: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        visited,
        vec!["inbound", "route", "hold", "recorded"],
        "an unlabelled edge is the default, so a branch is total"
    );

    // --------------------------------------------------- 2. a run that stopped
    /* A definition whose third node this build cannot execute: the run fails
    with two steps done, which is the state a `kill -9` leaves behind. */
    let interrupted = Definition::parse(&SCREENING.replace(
        "  - id: advance\n    type: validate.assert\n    config: { path: decision, equals: advance }",
        "  - id: advance\n    type: connection.http\n    config: { url: 'https://example.test' }",
    ))
    .expect("valid");

    let stopped = start_run(&owner, org, &def_hash).await;
    let run = engine::Run {
        id: stopped,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };

    /* Deliberately over the 32 KiB inline threshold, so every step's payload
    goes to the payload store and the row keeps only its hash. A resumed run
    has to read those back from the store — a reader that only looks at the
    column sees `null` for exactly the payloads big enough to matter, and
    continues with nothing. */
    let input = json!({ "decision": "advance", "transcript": "x".repeat(64 * 1024) });
    engine::start(
        &mut api::db::tenant_tx(&pool, &org.to_string())
            .await
            .expect("tx"),
        &store,
        &run,
        input.clone(),
    )
    .await
    .expect("recorded");

    let outcome = engine::execute(&pool, &store, &run, &interrupted, input.clone())
        .await
        .expect("the engine reports rather than panics");
    assert_eq!(
        outcome,
        State::Failed,
        "a node this build cannot run fails it"
    );

    let before: Vec<String> = completed(&owner, stopped).await;
    assert_eq!(before, vec!["inbound", "route"], "two steps got done");

    /* Now the same run, against the definition that can finish. The two steps
    that completed are not repeated — the engine reads their outputs from the
    chain — and the run finishes. */
    let outcome = engine::execute(
        &pool,
        &store,
        &run,
        &Definition::parse(SCREENING).expect("valid"),
        input,
    )
    .await
    .expect("resumed");
    assert_eq!(outcome, State::Completed);

    let after = completed(&owner, stopped).await;
    assert_eq!(
        after,
        vec!["inbound", "route", "advance", "recorded"],
        "it continued rather than starting over"
    );
    let started: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
          WHERE run_id = $1 AND event_type = 'step.started' AND node IN ('inbound','route')",
    )
    .bind(stopped)
    .fetch_one(&owner)
    .await
    .expect("count");
    assert_eq!(
        started, 2,
        "the steps that had already completed were not started a second time"
    );

    // ----------------------------------------------------- 4. cancellation
    let waiting = start_run(&owner, org, &def_hash).await;
    /* A reason is required. An intervention nobody explained is not evidence
    a year later, and the person pressing the button is the one who knows. */
    let (refused, _) = call(
        &app,
        "POST",
        &format!("/v1/runs/{waiting}/cancel"),
        &key,
        Some(r#"{"reason":"  "}"#),
    )
    .await;
    assert_eq!(
        refused,
        StatusCode::BAD_REQUEST,
        "a blank reason is no reason"
    );

    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{waiting}/cancel"),
        &key,
        Some(r#"{"reason":"started against the wrong environment"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["state"], "cancelled",
        "a run that never started stops at once"
    );

    let asked: Vec<(String, String)> =
        sqlx::query_as("SELECT event_type, actor FROM events WHERE run_id = $1 ORDER BY seq")
            .bind(waiting)
            .fetch_all(&owner)
            .await
            .expect("events");
    assert_eq!(asked[0].0, "run.cancel_requested");
    assert!(
        asked[0].1.starts_with("token:"),
        "the intervention names who asked: {:?}",
        asked[0]
    );

    /* A run already asked to stop does not start executing when the engine
    picks it up — the check is between steps, and the first one counts. */
    let run = engine::Run {
        id: waiting,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };
    let outcome = engine::execute(
        &pool,
        &store,
        &run,
        &Definition::parse(SCREENING).expect("valid"),
        json!({}),
    )
    .await
    .expect("executed");
    assert_eq!(outcome, State::Cancelled);
    assert!(
        completed(&owner, waiting).await.is_empty(),
        "nothing ran after the cancellation was asked for"
    );

    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{waiting}/cancel"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "cancelling twice: {body}");

    // ------------------------------------------------ 5. the chain verifies
    let (status, verified) = call(
        &app,
        "POST",
        &format!("/v1/runs/{run_id}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verified["exitCode"], 0, "{verified}");

    // ------------------------------------------------------- the list
    let (status, body) = call(&app, "GET", "/v1/runs?limit=50", &key, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().map(|a| a.len()), Some(4), "{body}");
    assert_eq!(
        body[0]["workflowName"], "Screening",
        "the list carries the name a person reads"
    );

    let (_, body) = call(&app, "GET", "/v1/runs?state=cancelled", &key, None).await;
    assert_eq!(body.as_array().map(|a| a.len()), Some(1), "filters apply");

    /* Free text and the window are the API's too. A browser filtering the page
    it was handed answers "no results" for a run that exists on the next one,
    which is a wrong answer rather than a slow one. */
    let one = body[0]["id"].as_str().unwrap().to_string();
    let (_, found) = call(
        &app,
        "GET",
        &format!("/v1/runs?q={}", &one[..8]),
        &key,
        None,
    )
    .await;
    assert_eq!(found.as_array().map(|a| a.len()), Some(1), "{found}");
    assert_eq!(found[0]["id"], one);

    let (_, by_name) = call(&app, "GET", "/v1/runs?q=creen", &key, None).await;
    assert_eq!(
        by_name.as_array().map(|a| a.len()),
        Some(4),
        "the workflow's name, case-insensitively: {by_name}"
    );

    let (_, wild) = call(&app, "GET", "/v1/runs?q=%25", &key, None).await;
    assert_eq!(
        wild.as_array().map(|a| a.len()),
        Some(0),
        "a per-cent sign is a per-cent sign, not a wildcard matching everything"
    );

    let (_, ahead) = call(
        &app,
        "GET",
        "/v1/runs?from=2999-01-01T00:00:00Z",
        &key,
        None,
    )
    .await;
    assert_eq!(
        ahead.as_array().map(|a| a.len()),
        Some(0),
        "the window is applied where the rows are"
    );

    let (status, _) = call(
        &app,
        "GET",
        &format!("/v1/runs/{}", Uuid::new_v4()),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A workflow with nothing promoted says so rather than 500ing.
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'empty', 'Empty', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    let (status, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "empty" }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("promote"),
        "{body}"
    );

    // ------------------------------------------------- 5. human-in-command
    /* The emergency brake. Three claims: everything covered stops, nothing new
    starts while it is engaged, and releasing takes two deliberate steps. */

    let doomed = start_run(&owner, org, &def_hash).await;
    let live = start_run(&owner, org, &def_hash).await;
    sqlx::query("UPDATE runs SET state = 'running' WHERE id = $1")
        .bind(live)
        .execute(&owner)
        .await
        .expect("running");

    /* `admin`, not `write`. A deploy key should not be able to stop a company;
    `write` runs workflows, this ends them. */
    let (refused, _) = call(
        &app,
        "POST",
        "/v1/killswitch",
        &key,
        Some(r#"{"scope":"org","reason":"incident 4412"}"#),
    )
    .await;
    assert_eq!(
        refused,
        StatusCode::FORBIDDEN,
        "a write key cannot stop an org"
    );

    let (no_reason, _) = call(
        &app,
        "POST",
        "/v1/killswitch",
        &admin,
        Some(r#"{"scope":"org","reason":"  "}"#),
    )
    .await;
    assert_eq!(
        no_reason,
        StatusCode::BAD_REQUEST,
        "a switch without a reason"
    );

    let engaged_at = std::time::Instant::now();
    let (status, switch) = call(
        &app,
        "POST",
        "/v1/killswitch",
        &admin,
        Some(r#"{"scope":"org","reason":"incident 4412, containment"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{switch}");
    assert!(
        switch["stopped"].as_i64().unwrap_or(0) >= 2,
        "it says what it caught, which is the number worth knowing: {switch}"
    );

    /* A run nobody was executing ends here — there is no engine to notice —
    and one that was running is asked to stop through the same cooperative
    signal a person pressing pause uses. */
    let states: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, state::text FROM runs WHERE id = ANY($1)")
            .bind(vec![doomed, live])
            .fetch_all(&owner)
            .await
            .expect("states");
    let by_id: std::collections::HashMap<Uuid, String> = states.into_iter().collect();
    assert_eq!(by_id[&doomed], "cancelled", "a pending run ends at once");

    let asked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
          WHERE run_id = $1 AND event_type = 'run.cancel_requested'",
    )
    .bind(live)
    .fetch_one(&owner)
    .await
    .expect("count");
    assert_eq!(asked, 1, "and one that is going is asked, not torn down");

    // The queue is drained, so nothing is handed out while the switch is on.
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM run_queue")
        .fetch_one(&owner)
        .await
        .expect("queue");
    assert_eq!(queued, 0, "the queue behind it is drained");

    /* The other half, and the one people forget: while it is engaged, nothing
    new starts. A switch that stops what is running and lets the next webhook
    start another has stopped nothing. */
    let (blocked, why) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(r#"{"workflow":"screening","input":{}}"#),
    )
    .await;
    assert_eq!(blocked, StatusCode::BAD_REQUEST, "{why}");
    assert!(
        why["message"]
            .as_str()
            .unwrap_or_default()
            .contains("incident 4412"),
        "and says why, in the words of whoever stopped it: {why}"
    );
    assert!(
        engaged_at.elapsed() < std::time::Duration::from_secs(5),
        "all of that inside the five seconds the DoD asks for: {:?}",
        engaged_at.elapsed()
    );

    // Engaging twice is not a second incident.
    let (again, _) = call(
        &app,
        "POST",
        "/v1/killswitch",
        &admin,
        Some(r#"{"scope":"org","reason":"same incident"}"#),
    )
    .await;
    assert_eq!(again, StatusCode::BAD_REQUEST);

    /* Releasing is two steps. The first proposes and describes; the second
    echoes the token. A switch a distracted click can release is a switch
    nobody trusts enough to engage. */
    let id = switch["id"].as_str().expect("an id").to_string();
    let (status, challenge) = call(
        &app,
        "POST",
        &format!("/v1/killswitch/{id}/disarm"),
        &admin,
        Some(r#"{}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{challenge}");
    assert_eq!(challenge["confirm"]["scope"], "org");
    assert_eq!(
        challenge["confirm"]["reason"], "incident 4412, containment",
        "it describes what is about to be released, not just that something is"
    );

    // Still engaged: proposing is not releasing.
    let (still, _) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(r#"{"workflow":"screening","input":{}}"#),
    )
    .await;
    assert_eq!(still, StatusCode::BAD_REQUEST, "step one changes nothing");

    let token = challenge["confirm"]["token"].as_str().expect("a token");
    let (wrong, _) = call(
        &app,
        "POST",
        &format!("/v1/killswitch/{id}/disarm"),
        &admin,
        Some(&format!(
            r#"{{"token":"{}","reason":"over"}}"#,
            Uuid::new_v4()
        )),
    )
    .await;
    assert_eq!(wrong, StatusCode::BAD_REQUEST, "somebody else's token");

    let (status, released) = call(
        &app,
        "POST",
        &format!("/v1/killswitch/{id}/disarm"),
        &admin,
        Some(&format!(
            r#"{{"token":"{token}","reason":"contained, rolled back"}}"#
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");

    let (allowed, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(r#"{"workflow":"screening","input":{}}"#),
    )
    .await;
    assert_eq!(allowed, StatusCode::ACCEPTED, "{body}");

    /* Nothing is restarted. The engine is not going to guess which of a
    hundred cancelled runs somebody still wanted. */
    let resurrected: i64 =
        sqlx::query_scalar("SELECT count(*) FROM runs WHERE id = ANY($1) AND state <> 'cancelled'")
            .bind(vec![doomed])
            .fetch_one(&owner)
            .await
            .expect("count");
    assert_eq!(resurrected, 0, "releasing restarts nothing");

    /* And the history survives both. Who stopped what, when, why, and who let
    it go — a switch that vanished when it was released would be a control
    nobody could audit. */
    let (_, history) = call(&app, "GET", "/v1/killswitch", &key, None).await;
    let all = history.as_array().expect("a list");
    assert_eq!(all.len(), 1, "one switch, closed rather than deleted");
    assert_eq!(all[0]["disarmReason"], "contained, rolled back");
    assert!(!all[0]["engagedBy"].as_str().unwrap_or_default().is_empty());

    // ------------------------------------------------ 6. delegation boundaries
    /* The other half of human-in-command, and the harder one. A kill-switch is
    a person reacting; a boundary is a decision made in advance about what is
    never delegated — and the workflow does not get a vote. */

    let (refused, why) = call(
        &app,
        "POST",
        "/v1/boundaries",
        &admin,
        Some(r#"{"nodeKind":"connection.http","matches":"(unclosed","reason":"x"}"#),
    )
    .await;
    assert_eq!(refused, StatusCode::BAD_REQUEST, "{why}");
    assert!(
        why["message"]
            .as_str()
            .unwrap_or_default()
            .contains("pattern"),
        "a boundary that could never match is refused where somebody can still          fix it — one that silently never fires is worse than none, because the          organisation believes it has one: {why}"
    );

    let (status, boundary) = call(
        &app,
        "POST",
        "/v1/boundaries",
        &admin,
        Some(
            r#"{"nodeKind":"connection.http","matches":"payout",
                "reason":"money leaving the company is decided by a person"}"#,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{boundary}");

    /* A definition that asks for no approval at all. That is the case worth
    testing: a boundary a workflow could opt out of would be a suggestion. */
    let unguarded = r#"
version: 1
name: screening
nodes:
  - id: start
    type: trigger.manual
  - id: send
    type: connection.http
    config:
      url: https://bank.test/payouts
edges:
  - { from: start, to: send }
"#;
    let (_, made) = call(&app, "POST", "/v1/definitions", &key, Some(unguarded)).await;
    let guarded_hash = made["defHash"].as_str().expect("hash").to_string();

    let crossing = start_run(&owner, org, &guarded_hash).await;
    let def: Definition = Definition::parse(unguarded).expect("parses");
    let crossing_run = engine::Run {
        id: crossing,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };
    let outcome = engine::execute(&pool, &store, &crossing_run, &def, json!({}))
        .await
        .expect("executes");

    assert_eq!(
        outcome,
        State::WaitingApproval,
        "an action the organisation does not delegate waits for a person,          whatever the workflow said"
    );

    let reached: Vec<(String, Value)> =
        sqlx::query_as("SELECT event_type, payload FROM events WHERE run_id = $1 ORDER BY seq")
            .bind(crossing)
            .fetch_all(&owner)
            .await
            .expect("events");

    let boundary_event = reached
        .iter()
        .find(|(t, _)| t == "boundary.reached")
        .expect("the log says which line was crossed");
    assert!(
        boundary_event.1["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("decided by a person"),
        "in the words of whoever drew it — \"policy\" is not something anybody          can act on: {:?}",
        boundary_event.1
    );

    /* It parks at an ordinary approval rather than a second kind. A person
    deciding whether an agent may move money should meet one mechanism, and the
    evidence a regulator reads should have one shape. */
    assert!(
        reached.iter().any(|(t, _)| t == "approval.requested"),
        "and the person meets the same approval as any other: {reached:?}"
    );
    /* And the action itself never ran. Proved by the absence of its step, not
    by a message: "this was stopped" is consistent with a payment that already
    went out. */
    assert!(
        !reached
            .iter()
            .any(|(t, p)| t == "step.started" && p["type"] == "connection.http"),
        "the action did not happen: {reached:?}"
    );

    /* A node that no boundary covers is untouched. A control that stopped
    everything would be switched off within a week. */
    let ordinary = start_run(&owner, org, &def_hash).await;
    let ordinary_run = engine::Run {
        id: ordinary,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };
    let outcome = engine::execute(
        &pool,
        &store,
        &ordinary_run,
        &Definition::parse(SCREENING).expect("parses"),
        json!({}),
    )
    .await
    .expect("executes");
    assert_ne!(outcome, State::WaitingApproval, "nothing else is affected");

    // ------------------------------------------------------- 7. the export
    /* Evidence somebody can take away. A run of two hundred steps, exported
    twice: once as the line-per-event stream a log pipeline eats, and once as
    the archive an auditor keeps. */

    let big = start_run(&owner, org, &def_hash).await;
    let big_run = engine::Run {
        id: big,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };
    engine::start(
        &mut api::db::tenant_tx(&pool, &org.to_string())
            .await
            .expect("tx"),
        &store,
        &big_run,
        json!({}),
    )
    .await
    .expect("started");

    /* Three hundred steps rather than the two hundred the DoD asks for, on
    purpose: the export reads the chain in pages of five hundred, and two
    hundred steps is four hundred events — one page, and the loop that fetches
    the next one would never run. A test that cannot reach the code it is about
    passes for the wrong reason.

    Every third payload is over the inline threshold so it spills to the store,
    which is the half of the bundle that has to be fetched rather than read
    from a column. */
    for step in 0..300 {
        let mut tx = api::db::tenant_tx(&pool, &org.to_string())
            .await
            .expect("tx");
        for kind in ["step.started", "step.completed"] {
            let payload = if step % 3 == 0 {
                json!({ "step": step, "blob": "x".repeat(40 * 1024) })
            } else {
                json!({ "step": step })
            };
            trazium_runtime::events::append(
                &mut tx,
                &store,
                org,
                trazium_runtime::events::NewEvent {
                    run_id: big,
                    event_type: kind.into(),
                    actor: "runtime".into(),
                    node: Some(format!("n{step}")),
                    payload,
                },
            )
            .await
            .expect("append");
        }
        tx.commit().await.expect("commit");
    }

    let started = std::time::Instant::now();
    let (status, jsonl) = raw(&app, &format!("/v1/runs/{big}/export"), &key).await;
    assert_eq!(status, StatusCode::OK);

    /* The claim that matters for a pipeline: one JSON object per line, every
    line parsing on its own. A pretty-printed record would put a newline in the
    middle of an object and Splunk would silently keep the fragment. */
    let text = String::from_utf8(jsonl).expect("utf-8");
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines.len() >= 600,
        "every event, one per line, across more than one page: {}",
        lines.len()
    );
    for line in &lines {
        let parsed: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("a line jq could not read: {e} — {line}"));
        assert!(parsed["seq"].is_i64(), "and it is an event: {line}");
    }
    assert!(
        text.ends_with('\n'),
        "the last line is terminated, or the last record is the one that gets lost"
    );

    let (status, bundle) = raw(&app, &format!("/v1/runs/{big}/export?format=bundle"), &key).await;
    assert_eq!(status, StatusCode::OK);

    /* A real bundle, written to the standalone verifier's fixtures when asked.
    Regenerate with TRAZIUM_WRITE_FIXTURE=1; the verifier's own tests then check
    a bundle this code actually produced, which is the only cross-implementation
    test that means anything. */
    if std::env::var("TRAZIUM_WRITE_FIXTURE").is_ok() {
        /* A compact run for the fixture, not the three-hundred-step one — a
        public repo does not want a four-megabyte binary. Four events, one
        payload small enough to ride inline and one over the threshold so it
        spills: both branches the verifier has to handle. */
        let small = start_run(&owner, org, &def_hash).await;
        let small_run = engine::Run {
            id: small,
            org_id: org,
            actor: "auditor@example.test".into(),
            env: "prod".into(),
        };
        engine::start(
            &mut api::db::tenant_tx(&pool, &org.to_string())
                .await
                .expect("tx"),
            &store,
            &small_run,
            json!({}),
        )
        .await
        .expect("started");
        let mut tx = api::db::tenant_tx(&pool, &org.to_string())
            .await
            .expect("tx");
        for (kind, payload) in [
            ("step.started", json!({ "node": "read", "small": true })),
            (
                "step.completed",
                json!({ "node": "read", "blob": "y".repeat(40 * 1024) }),
            ),
            ("run.completed", json!({})),
        ] {
            trazium_runtime::events::append(
                &mut tx,
                &store,
                org,
                trazium_runtime::events::NewEvent {
                    run_id: small,
                    event_type: kind.into(),
                    actor: "runtime".into(),
                    node: Some("read".into()),
                    payload,
                },
            )
            .await
            .expect("append");
        }
        tx.commit().await.expect("commit");

        let (_, fixture) = raw(
            &app,
            &format!("/v1/runs/{small}/export?format=bundle"),
            &key,
        )
        .await;
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../verify/tests/fixtures/real-export.tar"
            ),
            &fixture,
        )
        .expect("write the fixture");
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(30),
        "two hundred steps, both shapes, inside the DoD's thirty seconds: {:?}",
        started.elapsed()
    );

    /* Read the archive the way `tar` does, because a bundle only tar can open
    is the only kind worth shipping. */
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut at = 0usize;
    while at + 512 <= bundle.len() {
        let header = &bundle[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let name = String::from_utf8_lossy(&header[0..100])
            .trim_end_matches('\0')
            .to_string();
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&header[124..135]).trim_end_matches('\0'),
            8,
        )
        .expect("an octal size");
        at += 512;
        entries.push((name, bundle[at..at + size].to_vec()));
        at += size + (512 - size % 512) % 512;
    }

    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"events.jsonl"), "{names:?}");
    assert!(names.contains(&"manifest.json"), "{names:?}");
    assert!(names.contains(&"SHA256SUMS"), "{names:?}");
    assert!(names.contains(&"VERIFY.md"), "the custody cover: {names:?}");

    assert!(
        names.iter().filter(|n| n.starts_with("payloads/")).count() > 10,
        "the payloads the events point at, fetched from the store: {names:?}"
    );

    let manifest: Value = entries
        .iter()
        .find(|(n, _)| n == "manifest.json")
        .map(|(_, b)| serde_json::from_slice(b).expect("json"))
        .expect("a manifest");
    assert_eq!(manifest["run"], big.to_string());
    assert_eq!(
        manifest["org"],
        org.to_string(),
        "the org the hash is taken over, so a standalone verifier is self-contained"
    );
    assert!(manifest["chainHead"].as_str().unwrap_or_default().len() == 64);
    assert!(
        manifest["algorithms"]["files"]
            .as_str()
            .unwrap_or_default()
            .contains("sha256"),
        "it names its own algorithms rather than leaving somebody to guess"
    );

    /* The cover carries the seal and tells an auditor how to check it without
    us — the whole point of an evidence bundle. It names the chain head the
    manifest names, so the human page and the machine manifest cannot disagree
    about what was sealed. */
    let cover = entries
        .iter()
        .find(|(n, _)| n == "VERIFY.md")
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .expect("a cover page");
    let head = manifest["chainHead"].as_str().unwrap_or_default();
    assert!(
        cover.contains(head),
        "the seal on the cover is the chain head"
    );
    assert!(
        cover.contains("shasum -a 256 -c SHA256SUMS"),
        "the check anyone can run"
    );
    assert!(cover.contains("trazium-verify"), "and the independent one");
    assert!(cover.contains(&big.to_string()), "and which run this is");

    /* Every digest in the manifest is the digest of the bytes in the archive.
    A manifest that describes a different file than the one it travels with is
    worse than no manifest: it is a checksum that passes on the wrong data. */
    let files = manifest["files"].as_array().expect("a file list");
    assert!(
        files.iter().any(|f| {
            f["path"] == "VERIFY.md" && !f["sha256"].as_str().unwrap_or_default().is_empty()
        }),
        "the cover is itself integrity-covered, so a tampered cover is caught too"
    );
    assert!(files.len() > 10);
    for file in files {
        let path = file["path"].as_str().expect("a path");
        let stated = file["sha256"].as_str().unwrap_or_default();
        if stated.is_empty() {
            continue;
        }
        let (_, bytes) = entries
            .iter()
            .find(|(n, _)| n == path)
            .unwrap_or_else(|| panic!("{path} is in the manifest and in the archive"));
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        sha2::Digest::update(&mut hasher, bytes);
        let actual: String = sha2::Digest::finalize(hasher)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(actual, stated, "{path}");
    }

    /* And the file `shasum -a 256 -c` reads, so verifying needs no tooling of
    ours at all. */
    let sums = entries
        .iter()
        .find(|(n, _)| n == "SHA256SUMS")
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .expect("SHA256SUMS");
    assert!(sums.contains("  events.jsonl\n"), "{sums}");

    owner.close().await;
}

/// Poll until the run stops moving. The API returns as soon as the run exists,
/// so a test that reads immediately reads `pending` — which is true, and not
/// what it wants to assert.
async fn settle(app: &Router, key: &str, id: &str) -> Value {
    for _ in 0..100 {
        let (_, body) = call(app, "GET", &format!("/v1/runs/{id}"), key, None).await;
        if matches!(
            body["state"].as_str(),
            Some("completed" | "failed" | "cancelled")
        ) {
            return body;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("run {id} never finished");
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

async fn completed(owner: &PgPool, run: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT node FROM events
          WHERE run_id = $1 AND event_type = 'step.completed' ORDER BY seq",
    )
    .bind(run)
    .fetch_all(owner)
    .await
    .expect("completed steps")
}

/// A run row without going through the API, for the cases that drive the
/// engine directly.
async fn start_run(owner: &PgPool, org: Uuid, def_hash: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger)
         VALUES ($1, 'screening', 'prod', $2, 'pending', 'manual') RETURNING id",
    )
    .bind(org)
    .bind(def_hash)
    .fetch_one(owner)
    .await
    .expect("run")
}

fn router(pool: &PgPool, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(100_000)),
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
    body: Option<&str>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = match body {
        // A definition arrives as YAML and everything else as JSON, which is
        // exactly how a customer's own client would send them.
        Some(b) => req
            .header(
                "content-type",
                if b.trim_start().starts_with('{') {
                    "application/json"
                } else {
                    "application/yaml"
                },
            )
            .body(Body::from(b.to_string())),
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

/// A response as bytes, for the endpoints that do not answer JSON.
async fn raw(app: &Router, uri: &str, token: &str) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method("GET")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .expect("request");

    let response = app.clone().oneshot(req).await.expect("response");
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024 * 1024)
        .await
        .expect("body");
    (status, body.to_vec())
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
