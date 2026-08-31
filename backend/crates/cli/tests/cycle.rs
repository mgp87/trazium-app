//! The DoD, run end to end: edit a YAML, `push`, `promote`, produce a run,
//! `verify` — without touching the UI.
//!
//! Against a real api on a real socket with a real Postgres behind it. The
//! server is this workspace's own router, served on an ephemeral port; the CLI
//! talks to it over HTTP with a token it was given, exactly as a customer's
//! pipeline would. Nothing is stubbed, because what is being checked is that
//! the cycle works, and a stub cannot fail the way a wrong URL or a missing
//! scope can.

use std::{path::PathBuf, sync::Arc};

use api::auth::{AppState, RateLimiter, mint};
use sqlx::PgPool;
use trazium_cli::{Client, Config, logs, promote, push, validate, verify};
use uuid::Uuid;

const TEST_DB: &str = "trazium_cli_test";

const SCREENING: &str = r#"# The file a customer commits.
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook
    position: { x: 0, y: 0 }
    config:
      path: /hooks/screening
  - id: score
    type: model.llm
    position: { x: 240, y: 0 }
edges:
  - { from: inbound, to: score }
"#;

#[tokio::test]
async fn the_whole_cycle_without_touching_the_ui() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    // ------------------------------------------------------ a real server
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','cli-acme') RETURNING id")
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

    let minted = mint("api");
    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1, 'ci', $2, $3, ARRAY['read','write','deploy']::token_scope[], 'test')",
    )
    .bind(org)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .execute(&owner)
    .await
    .expect("token");

    let state = AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(&app_url),
        limits: Arc::new(RateLimiter::per_minute(10_000)),
        // No throttle in tests: one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        workos: api::workos::Workos::from_env(),
        payloads: Arc::new(trazium_core::payload::PayloadStore::Fs(
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-cli-payloads")),
        )),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind an ephemeral port");
    let api_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        axum::serve(listener, api::router(state)).await.ok();
    });

    // ------------------------------------------------------- a working copy
    let workdir = std::env::temp_dir().join(format!("trazium-cli-cycle-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&workdir).expect("workdir");
    let file = workdir.join("screening.yaml");
    std::fs::write(&file, SCREENING).expect("write the definition");
    let paths = vec![file.clone()];

    // ----------------------------------------------------------- validate
    /* No token has been used yet, and no request made: `validate` is the
    pre-push hook, and it has to work on a laptop with no network. */
    let lines = validate(&paths).expect("the definition is valid");
    assert!(lines[0].starts_with("ok "), "{lines:?}");
    assert!(lines[0].contains("screening"));

    std::fs::write(&file, SCREENING.replace("type: model.llm", "type: made.up")).expect("break it");
    let broken = validate(&paths).expect_err("an unknown node type is refused");
    assert!(broken.to_string().contains("1 of 1"), "{broken}");
    std::fs::write(&file, SCREENING).expect("fix it");

    // -------------------------------------------------------------- login
    let config = Config {
        api: api_url.clone(),
        token: minted.secret.clone(),
    };
    let client = Client::new(config.clone());
    let who = client.me().await.expect("the token works");
    assert_eq!(who["org"]["slug"], "cli-acme");

    // --------------------------------------------------------------- push
    let pushed = push(&client, &paths).await.expect("push");
    let hash = pushed[0]
        .split_whitespace()
        .next()
        .expect("the hash is printed first")
        .to_string();
    assert_eq!(hash.len(), 64);

    // Pushing the same file again is quiet and lands on the same version.
    let again = push(&client, &paths).await.expect("push again");
    assert_eq!(again[0].split_whitespace().next().unwrap(), hash);

    // ------------------------------------------------------------ promote
    /* By path, not by hash: a pipeline that just pushed a file should not have
    to scrape the previous command's output. */
    let moved = promote(&client, "screening", "prod", file.to_str().unwrap())
        .await
        .expect("promote");
    assert!(moved.contains("screening @ prod"), "{moved}");
    assert!(
        moved.contains("nothing ->"),
        "nothing was live before: {moved}"
    );

    // By hash works too, and promoting what is already live is quiet.
    let again = promote(&client, "screening", "prod", &hash)
        .await
        .expect("promote again");
    assert!(again.contains(&hash[..12]), "{again}");

    // ------------------------------------------------------------- verify
    /* The promotion itself produced a chain — the organisation's control-plane
    run — so there is something to verify before the runtime exists (F-020).
    When it does, this same command verifies an execution instead. */
    let control = api::refs::control_run(org).to_string();
    let (code, lines) = verify(&client, &control).await.expect("verify");
    assert_eq!(code, 0, "an intact chain exits 0: {lines:?}");
    assert!(lines.iter().any(|l| l.contains("chain.walk")), "{lines:?}");
    assert!(
        lines.iter().all(|l| !l.contains("FAIL")),
        "nothing diverges: {lines:?}"
    );

    // --------------------------------------------------------------- logs
    /* The same chain, read as a person rather than as a gate. Every event the
    log holds reaches the terminal — a timeline that stopped at the first page
    would be one that lies about the run. */
    let timeline = logs(&client, &control).await.expect("logs");
    let seqs: Vec<i64> =
        sqlx::query_scalar("SELECT seq FROM events WHERE run_id = $1 ORDER BY seq")
            .bind(api::refs::control_run(org))
            .fetch_all(&owner)
            .await
            .expect("the chain as the database holds it");
    for seq in &seqs {
        assert!(
            timeline.iter().any(|l| l.contains(&format!("  {seq}  "))),
            "seq {seq} is in the log and not in the timeline: {timeline:?}"
        );
    }
    assert!(
        timeline.iter().any(|l| l.contains("ref.updated")),
        "and each line names what happened: {timeline:?}"
    );

    // The gate a pipeline relies on: tamper below the application, and the
    // exit code changes without anything else changing.
    sqlx::query("UPDATE events SET actor = 'someone-else' WHERE run_id = $1 AND seq = 1")
        .bind(api::refs::control_run(org))
        .execute(&owner)
        .await
        .expect("tamper as the owner");

    let (code, lines) = verify(&client, &control).await.expect("verify");
    assert_eq!(code, 1, "a diverged chain exits 1: {lines:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("FAIL") && l.contains("seq 1")),
        "and says where: {lines:?}"
    );

    // ------------------------------------------------------------ refusals
    let missing = verify(&client, &Uuid::new_v4().to_string()).await;
    assert!(missing.is_err(), "a run nobody has is an error, not a pass");

    let bad = Client::new(Config {
        api: api_url,
        token: "trz_api_dead_beef".into(),
    });
    let err = bad.me().await.expect_err("a bad token is refused");
    assert!(
        err.to_string().contains("authentication"),
        "the api's own message reaches the terminal: {err}"
    );

    owner.close().await;
    std::fs::remove_dir_all(&workdir).ok();
}

/// `push` is all-or-nothing: a broken file in the set stops the whole set.
#[tokio::test]
async fn a_broken_file_stops_the_batch() {
    let workdir = std::env::temp_dir().join(format!("trazium-cli-batch-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&workdir).expect("workdir");

    let good = workdir.join("good.yaml");
    let bad = workdir.join("bad.yaml");
    std::fs::write(&good, SCREENING).expect("write");
    std::fs::write(&bad, "version: 1\nname: x\nnodes: [oops\n").expect("write");

    let client = Client::new(Config {
        // Never reached: the local read fails first, which is the point.
        api: "http://127.0.0.1:1".into(),
        token: "unused".into(),
    });
    let err = push(&client, &[good, bad])
        .await
        .expect_err("the batch is refused");
    assert!(
        err.to_string().contains("line"),
        "and names the line in the file that broke it: {err}"
    );

    std::fs::remove_dir_all(&workdir).ok();
}

/// Nothing to do is a usage error, not a silent success.
#[test]
fn empty_input_is_refused() {
    assert!(validate(&[] as &[PathBuf]).is_err());
}
