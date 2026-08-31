//! What the chain promises under contention, checked against a real Postgres.
//!
//!   1. a thousand concurrent appends to one run produce a thousand events:
//!      gapless `seq`, every link recomputing, no duplicates;
//!   2. the recomputation is the real one — corrupt a stored hash and the walk
//!      names the exact `seq` where it stops matching;
//!   3. `GET /v1/runs/{id}/events` returns that same chain, in order, paged;
//!   4. another tenant's run is indistinguishable from one that never existed.
//!
//! Skipped when TEST_DATABASE_URL is unset, like the other database tests.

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
use trazium_core::{
    event::{Event, GENESIS},
    payload::{FsStore, PayloadStore},
};
use trazium_runtime::events::{NewEvent, StoredEvent, append, fetch};
use uuid::Uuid;

const TEST_DB: &str = "trazium_chain_test";
const EVENTS: i64 = 1_000;

#[tokio::test]
async fn the_chain_survives_contention_and_names_a_tamper() {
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
    let org_a: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('A','chain-a') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org a");
    let org_b: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('B','chain-b') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org b");
    let reader = seed_token(&owner, org_a, &["read"]).await;
    owner.close().await;

    let pool = api::db::connect(&app_url);
    let payload_root = std::env::temp_dir().join(format!("trazium-chain-{}", Uuid::new_v4()));
    let store = Arc::new(PayloadStore::Fs(FsStore::new(&payload_root)));
    let run = Uuid::new_v4();

    // ------------------------------------------------- 1. under contention
    let mut appending = tokio::task::JoinSet::new();
    for i in 0..EVENTS {
        let pool = pool.clone();
        let store = store.clone();
        appending.spawn(async move {
            let mut tx = api::db::tenant_tx(&pool, &org_a.to_string())
                .await
                .expect("tenant tx");
            let stored = append(
                &mut tx,
                &store,
                org_a,
                NewEvent {
                    run_id: run,
                    event_type: "step.completed".into(),
                    actor: "test".into(),
                    node: Some(format!("node-{i}")),
                    payload: json!({ "i": i }),
                },
            )
            .await
            .expect("append");
            tx.commit().await.expect("commit");
            stored.seq
        });
    }
    let mut seqs: Vec<i64> = Vec::new();
    while let Some(done) = appending.join_next().await {
        seqs.push(done.expect("the append task must not panic"));
    }
    seqs.sort_unstable();
    assert_eq!(seqs.len() as i64, EVENTS);
    assert_eq!(
        seqs,
        (1..=EVENTS).collect::<Vec<_>>(),
        "every append got its own seq, gapless, no duplicates"
    );

    let stored = read_all(&pool, org_a, run).await;
    assert_eq!(stored.len() as i64, EVENTS);
    assert_eq!(
        walk(org_a, &stored),
        Ok(()),
        "the chain recomputes end to end"
    );

    // Through a tenant transaction, like everything else: chain_heads is
    // behind RLS too, and a pool with no tenant set sees no rows at all.
    let mut tx = api::db::tenant_tx(&pool, &org_a.to_string())
        .await
        .expect("tenant tx");
    let head: (i64, String) =
        sqlx::query_as("SELECT seq, event_hash FROM chain_heads WHERE org_id = $1 AND run_id = $2")
            .bind(org_a)
            .bind(run)
            .fetch_one(&mut *tx)
            .await
            .expect("the head exists");
    tx.commit().await.expect("commit");
    assert_eq!(head.0, EVENTS, "the head kept up with the appends");
    assert_eq!(
        head.1,
        stored[stored.len() - 1].event_hash,
        "the head is the last event's hash"
    );

    // ------------------------------------------------------- 2. the tamper
    let mut tampered = read_all(&pool, org_a, run).await;
    tampered[41].payload_hash = "0".repeat(64); // seq 42
    assert_eq!(
        walk(org_a, &tampered),
        Err(42),
        "a changed payload hash is caught at its own seq, not at the end"
    );

    let mut relinked = read_all(&pool, org_a, run).await;
    relinked.remove(9); // drop seq 10 entirely
    assert_eq!(
        walk(org_a, &relinked),
        Err(11),
        "removing an event breaks the link of the one that followed it"
    );

    // ------------------------------------------------------ 3. the endpoint
    let app = router(&app_url, store.clone());
    let (status, body) = call(
        &app,
        &format!("/v1/runs/{run}/events?limit=250"),
        Some(&reader),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first_page: Vec<Value> = body["events"].as_array().cloned().expect("events");
    assert_eq!(first_page.len(), 250);
    assert_eq!(first_page[0]["seq"], 1, "seq order, oldest first");
    assert_eq!(body["nextAfter"], 250);
    assert_eq!(
        first_page[0]["type"], "step.completed",
        "the wire name is `type`, as the app's seam expects"
    );

    let (_, body) = call(
        &app,
        &format!("/v1/runs/{run}/events?after=990&limit=250"),
        Some(&reader),
    )
    .await;
    assert_eq!(
        body["events"].as_array().unwrap().len(),
        10,
        "the tail is short"
    );
    assert_eq!(body["nextAfter"], Value::Null, "and says so");

    // Same chain through both doors: the raw view cannot show something the
    // API does not.
    let (_, body) = call(
        &app,
        &format!("/v1/runs/{run}/events?limit=1000"),
        Some(&reader),
    )
    .await;
    let via_http: Vec<String> = body["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["eventHash"].as_str().unwrap().to_string())
        .collect();
    let direct: Vec<String> = stored.iter().map(|e| e.event_hash.clone()).collect();
    assert_eq!(via_http, direct);

    // ------------------------------------------- 3b. a payload that spilled
    /* Over the inline threshold the row keeps only the hash, and the bytes go
    to the store — but the chain covers them exactly as before, and the api
    hands them back through the same address. */
    let big = json!({ "transcript": "x".repeat(64 * 1024) });
    let mut tx = api::db::tenant_tx(&pool, &org_a.to_string())
        .await
        .expect("tenant tx");
    let spilled = append(
        &mut tx,
        &store,
        org_a,
        NewEvent {
            run_id: run,
            event_type: "llm.called".into(),
            actor: "test".into(),
            node: Some("model".into()),
            payload: big.clone(),
        },
    )
    .await
    .expect("append a big payload");
    tx.commit().await.expect("commit");

    assert!(
        spilled.payload.is_none(),
        "a payload over the threshold does not travel in the row"
    );
    assert_eq!(
        store
            .get(&spilled.payload_hash)
            .await
            .expect("from the store"),
        trazium_core::canon::canonicalise(&big)
            .unwrap()
            .into_bytes(),
        "what the store holds is the canonical form the event hashed"
    );

    let with_spilled = read_all(&pool, org_a, run).await;
    assert_eq!(
        walk(org_a, &with_spilled),
        Ok(()),
        "the chain still recomputes"
    );

    let (status, body) = call(
        &app,
        &format!("/v1/payloads/{}", spilled.payload_hash),
        Some(&reader),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the api serves what the store holds"
    );
    assert_eq!(body, big, "byte for byte, through the address alone");

    let (status, _) = call(
        &app,
        &format!("/v1/payloads/{}", "0".repeat(64)),
        Some(&reader),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "an address nobody stored");

    let (status, _) = call(&app, "/v1/payloads/../../etc/passwd", Some(&reader)).await;
    assert_ne!(
        status,
        StatusCode::OK,
        "the address is validated, not merely escaped"
    );

    // -------------------------------------------------- 4. one tenant only
    let stranger = {
        let owner = PgPool::connect(&owner_url).await.expect("connect owner");
        let t = seed_token(&owner, org_b, &["read"]).await;
        owner.close().await;
        t
    };
    let (status, _) = call(&app, &format!("/v1/runs/{run}/events"), Some(&stranger)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another tenant's run is not a 403 that confirms it exists"
    );

    let (status, _) = call(
        &app,
        &format!("/v1/runs/{}/events", Uuid::new_v4()),
        Some(&reader),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "and neither is a run nobody has"
    );

    let (status, _) = call(&app, &format!("/v1/runs/{run}/events"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "the log is not public");

    let (status, _) = call(&app, &format!("/v1/payloads/{}", "0".repeat(64)), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "and neither are payloads");

    tokio::fs::remove_dir_all(&payload_root).await.ok();
}

/// Recompute every link from the stored fields. `Err(seq)` is the first event
/// whose hash does not match what its contents and predecessor imply — the
/// same answer `verify` will give a customer (F-012).
fn walk(org_id: Uuid, events: &[StoredEvent]) -> Result<(), i64> {
    let mut prev = GENESIS.to_string();
    for e in events {
        let recomputed = Event {
            org_id,
            run_id: e.run_id,
            seq: e.seq,
            event_type: e.event_type.clone(),
            actor: e.actor.clone(),
            node: e.node.clone(),
            payload_hash: e.payload_hash.clone(),
            payload_bytes: e.payload_bytes,
            created_at: e.created_at,
        }
        .chain(&prev)
        .expect("stored events canonicalise");

        if recomputed != e.event_hash {
            return Err(e.seq);
        }
        prev = e.event_hash.clone();
    }
    Ok(())
}

async fn read_all(pool: &PgPool, org: Uuid, run: Uuid) -> Vec<StoredEvent> {
    let mut tx = api::db::tenant_tx(pool, &org.to_string())
        .await
        .expect("tenant tx");
    let all = fetch(&mut tx, run, 0, EVENTS + 1).await.expect("fetch");
    tx.commit().await.expect("commit");
    all
}

fn router(app_url: &str, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(app_url),
        limits: Arc::new(RateLimiter::per_minute(10_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads,
        workos: api::workos::Workos::from_env(),
    })
}

async fn call(app: &Router, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::builder().method("GET").uri(uri);
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_token(owner: &PgPool, org: Uuid, scopes: &[&str]) -> String {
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
