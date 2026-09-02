//! `/v1/usage` — what this organisation actually ran.
//!
//! Every figure here is counted from a row somebody can go and look at: runs
//! from `runs`, decisions from `approvals`, tokens from the `llm.called` events
//! that reported them. Nothing is modelled, smoothed or estimated.
//!
//! What is deliberately absent is money. Nothing in this schema knows what a
//! model costs — there is no price catalogue, and there will not be one until
//! billing (F-051) brings one with an effective date, because a price without
//! one is a number that silently rewrites last month's invoice. A usage screen
//! showing `$0.00` for real traffic would be worse than one showing nothing:
//! zero reads as free.
//!
//! The buckets are made by the database rather than by this file. `date_trunc`
//! plus `generate_series` gives every interval in the window, including the
//! ones with no runs in them — a chart that omits its empty hours is a chart
//! that lies about the shape of a day.

use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

#[derive(Debug, Deserialize)]
pub struct RangeQuery {
    pub range: Option<String>,
}

/// How far back, and how finely.
struct Window {
    range: &'static str,
    /// A Postgres interval, as `date_trunc` and `generate_series` take it.
    grain: &'static str,
    hours: i64,
}

fn window_of(range: Option<&str>) -> ApiResult<Window> {
    match range.unwrap_or("7d") {
        "24h" => Ok(Window {
            range: "24h",
            grain: "hour",
            hours: 24,
        }),
        "7d" => Ok(Window {
            range: "7d",
            grain: "day",
            hours: 24 * 7,
        }),
        "30d" => Ok(Window {
            range: "30d",
            grain: "day",
            hours: 24 * 30,
        }),
        other => Err(ApiError::BadRequest(format!(
            "`{other}` is not a range — use 24h, 7d or 30d"
        ))),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    pub start: DateTime<Utc>,
    pub runs: i64,
    pub failed: i64,
    pub approvals: i64,
    pub p50_ms: i64,
    pub p95_ms: i64,
    pub tokens: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slice {
    pub key: String,
    pub label: String,
    pub runs: i64,
    pub failed: i64,
    pub p95_ms: i64,
    pub tokens: i64,
    /// Fraction of the window's runs, precomputed so the bar and the figure
    /// cannot disagree.
    pub share: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUsage {
    pub model: String,
    pub provider: String,
    pub calls: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    /// Mean tokens out per call — the figure that moves a forecast most.
    pub avg_out_per_call: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub runs: i64,
    pub failed: i64,
    pub approvals: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub p50_ms: i64,
    pub p95_ms: i64,
    /// Runs whose chain has been walked, and those where it did not add up.
    pub verified: i64,
    pub divergences: i64,
}

/// What the plan allows, and where this month stands against it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Runs started this calendar month.
    pub runs_used: i64,
    /// Zero means unmetered — a plan somebody negotiated, not a plan of none.
    pub runs_allowed: i64,
    pub resets_at: DateTime<Utc>,
    /// How far back the record goes. Runs older than this are expired whole.
    pub retention_days: i32,
    pub concurrency: i32,
    /// The oldest run still held, which is what a retention figure means in
    /// practice — a promise of ninety days with three days of history is a
    /// number that needs the other number beside it.
    pub oldest_run: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub range: String,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub grain: String,
    pub buckets: Vec<Bucket>,
    pub totals: Totals,
    pub by_workflow: Vec<Slice>,
    pub by_environment: Vec<Slice>,
    pub by_trigger: Vec<Slice>,
    pub models: Vec<ModelUsage>,
    pub plan: Plan,
}

/// `GET /v1/usage?range=24h|7d|30d`
pub async fn report(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<RangeQuery>,
) -> ApiResult<Json<UsageReport>> {
    auth.require(Scope::Read)?;
    let window = window_of(query.range.as_deref())?;
    let to = Utc::now();
    let from = to - chrono::Duration::hours(window.hours);

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    /* Every interval in the window, including the empty ones. A chart that
    omits the hours nothing happened in is a chart that lies about the shape
    of a day. */
    let bucket_rows = sqlx::query(&format!(
        "WITH spans AS (
           SELECT generate_series(
                    date_trunc('{grain}', $1::timestamptz),
                    date_trunc('{grain}', $2::timestamptz),
                    interval '1 {grain}'
                  ) AS start
         )
         SELECT s.start,
                count(r.id)                                   AS runs,
                count(r.id) FILTER (WHERE r.state = 'failed')  AS failed,
                coalesce(sum(r.tokens), 0)::bigint             AS tokens,
                coalesce(percentile_disc(0.5) WITHIN GROUP (
                  ORDER BY r.duration_ms) FILTER (WHERE r.duration_ms IS NOT NULL), 0) AS p50,
                coalesce(percentile_disc(0.95) WITHIN GROUP (
                  ORDER BY r.duration_ms) FILTER (WHERE r.duration_ms IS NOT NULL), 0) AS p95,
                (SELECT count(*) FROM approvals a
                  WHERE a.requested_at >= s.start
                    AND a.requested_at <  s.start + interval '1 {grain}') AS approvals
           FROM spans s
           LEFT JOIN runs r
             ON r.started_at >= s.start
            AND r.started_at <  s.start + interval '1 {grain}'
          GROUP BY s.start
          ORDER BY s.start",
        grain = window.grain
    ))
    .bind(from)
    .bind(to)
    .fetch_all(&mut *tx)
    .await?;

    let buckets: Vec<Bucket> = bucket_rows
        .iter()
        .map(|r| Bucket {
            start: r.get("start"),
            runs: r.get("runs"),
            failed: r.get("failed"),
            approvals: r.get("approvals"),
            p50_ms: r.get::<i64, _>("p50"),
            p95_ms: r.get::<i64, _>("p95"),
            tokens: r.get("tokens"),
        })
        .collect();

    let totals_row = sqlx::query(
        "SELECT count(*)                                        AS runs,
                count(*) FILTER (WHERE state = 'failed')        AS failed,
                count(*) FILTER (WHERE chain_ok IS NOT NULL)    AS verified,
                count(*) FILTER (WHERE chain_ok IS FALSE)       AS divergences,
                coalesce(sum(tokens), 0)::bigint                AS tokens,
                coalesce(percentile_disc(0.5) WITHIN GROUP (
                  ORDER BY duration_ms) FILTER (WHERE duration_ms IS NOT NULL), 0) AS p50,
                coalesce(percentile_disc(0.95) WITHIN GROUP (
                  ORDER BY duration_ms) FILTER (WHERE duration_ms IS NOT NULL), 0) AS p95
           FROM runs WHERE started_at >= $1",
    )
    .bind(from)
    .fetch_one(&mut *tx)
    .await?;

    let approvals: i64 =
        sqlx::query_scalar("SELECT count(*) FROM approvals WHERE requested_at >= $1")
            .bind(from)
            .fetch_one(&mut *tx)
            .await?;

    /* Tokens split the way a provider bills them, from the events that
    reported them. `runs.tokens` is the same figure summed, which is what the
    buckets use — one number, two granularities, both from the same source. */
    let split = sqlx::query(
        "SELECT coalesce(sum((payload->>'input_tokens')::bigint), 0)::bigint  AS tokens_in,
                coalesce(sum((payload->>'output_tokens')::bigint), 0)::bigint AS tokens_out
           FROM events
          WHERE event_type = 'llm.called' AND created_at >= $1",
    )
    .bind(from)
    .fetch_one(&mut *tx)
    .await?;

    let total_runs: i64 = totals_row.get("runs");
    let totals = Totals {
        runs: total_runs,
        failed: totals_row.get("failed"),
        approvals,
        tokens_in: split.get("tokens_in"),
        tokens_out: split.get("tokens_out"),
        p50_ms: totals_row.get::<i64, _>("p50"),
        p95_ms: totals_row.get::<i64, _>("p95"),
        verified: totals_row.get("verified"),
        divergences: totals_row.get("divergences"),
    };

    let mut by_workflow = slice_by(&mut tx, "r.workflow_slug", from, total_runs).await?;
    /* The workflow's display name, which only the join knows. Environments and
    triggers are their own labels. */
    let names = sqlx::query("SELECT slug, name FROM workflows")
        .fetch_all(&mut *tx)
        .await?;
    for slice in &mut by_workflow {
        if let Some(row) = names
            .iter()
            .find(|n| n.get::<String, _>("slug") == slice.key)
        {
            slice.label = row.get("name");
        }
    }

    let by_environment = slice_by(&mut tx, "r.env_slug", from, total_runs).await?;
    let by_trigger = slice_by(&mut tx, "r.trigger::text", from, total_runs).await?;

    /* What each model was asked, from its own events. A model that was called
    once is in this list once — the catalogue of what exists is not the same
    question as what ran. */
    let model_rows = sqlx::query(
        "SELECT payload->>'model'    AS model,
                payload->>'provider' AS provider,
                count(*)             AS calls,
                coalesce(sum((payload->>'input_tokens')::bigint), 0)::bigint  AS tokens_in,
                coalesce(sum((payload->>'output_tokens')::bigint), 0)::bigint AS tokens_out
           FROM events
          WHERE event_type = 'llm.called' AND created_at >= $1
            AND payload->>'model' IS NOT NULL
          GROUP BY 1, 2
          ORDER BY calls DESC",
    )
    .bind(from)
    .fetch_all(&mut *tx)
    .await?;

    let limits =
        sqlx::query("SELECT retention_days, concurrency FROM tenant_limits WHERE org_id = $1")
            .bind(auth.org_id())
            .fetch_optional(&mut *tx)
            .await?;

    let oldest_run: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT min(started_at) FROM runs")
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    let standing = trazium_runtime::quota::standing(&pool, auth.org_id()).await?;
    let plan = Plan {
        runs_used: standing.used,
        runs_allowed: standing.allowed,
        resets_at: standing.resets,
        retention_days: limits
            .as_ref()
            .map(|r| r.get("retention_days"))
            .unwrap_or(90),
        concurrency: limits.as_ref().map(|r| r.get("concurrency")).unwrap_or(5),
        oldest_run,
    };

    let models = model_rows
        .iter()
        .map(|r| {
            let calls: i64 = r.get("calls");
            let tokens_out: i64 = r.get("tokens_out");
            ModelUsage {
                model: r.get("model"),
                provider: r
                    .get::<Option<String>, _>("provider")
                    .unwrap_or_else(|| "unknown".into()),
                calls,
                tokens_in: r.get("tokens_in"),
                tokens_out,
                avg_out_per_call: if calls > 0 { tokens_out / calls } else { 0 },
            }
        })
        .collect();

    Ok(Json(UsageReport {
        range: window.range.to_string(),
        from,
        to,
        grain: window.grain.to_string(),
        buckets,
        totals,
        by_workflow,
        by_environment,
        by_trigger,
        models,
        plan,
    }))
}

/// One rollup, by whichever column names the dimension.
///
/// The column is a literal from this file and never from a request — the three
/// call sites below are the whole set, which is why this takes a `&str` at all
/// rather than a parameter a caller could widen.
async fn slice_by(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    column: &str,
    from: DateTime<Utc>,
    total_runs: i64,
) -> ApiResult<Vec<Slice>> {
    let rows = sqlx::query(&format!(
        "SELECT {column} AS key,
                count(*)                                 AS runs,
                count(*) FILTER (WHERE r.state = 'failed') AS failed,
                coalesce(sum(r.tokens), 0)::bigint       AS tokens,
                coalesce(percentile_disc(0.95) WITHIN GROUP (
                  ORDER BY r.duration_ms) FILTER (WHERE r.duration_ms IS NOT NULL), 0) AS p95
           FROM runs r
          WHERE r.started_at >= $1
          GROUP BY 1
          ORDER BY runs DESC"
    ))
    .bind(from)
    .fetch_all(&mut **tx)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            let key: String = r.get("key");
            let runs: i64 = r.get("runs");
            Slice {
                label: key.clone(),
                key,
                runs,
                failed: r.get("failed"),
                p95_ms: r.get::<i64, _>("p95"),
                tokens: r.get("tokens"),
                share: if total_runs > 0 {
                    runs as f64 / total_runs as f64
                } else {
                    0.0
                },
            }
        })
        .collect())
}

/* ---------------------------------------------------------------- overview

The first screen anybody sees, and the one whose figures get quoted in a
meeting. Each is folded from the rows the tables underneath it render, in
one round trip, so a scoped overview can never disagree with the scoped list
below it. */

#[derive(Debug, Deserialize)]
pub struct ScopeQuery {
    /// Narrow to one project, by slug. Absent is the whole organisation.
    pub project: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub runs24h: i64,
    pub failures24h: i64,
    pub awaiting_approval: i64,
    /// Runs whose chain has been walked, and those where it did not add up.
    pub verified: i64,
    pub divergences: i64,
    /// Model tokens over the trailing thirty days.
    ///
    /// Not money. Nothing in this schema knows what a model costs until
    /// billing (F-051) brings a price list with an effective date, and a
    /// dashboard reading `$0.00` over real traffic would be worse than one
    /// reading nothing — zero reads as free.
    pub tokens30d: i64,
}

/// Only the runs of one project, when a project was named.
///
/// A project is a column on the workflow, so the filter is a join rather than
/// something the browser does after the fact — a scope that narrowed on
/// arrival would page through rows it then threw away.
const IN_SCOPE: &str = "($1::text IS NULL OR r.workflow_slug IN (
     SELECT w.slug FROM workflows w
      WHERE w.project_id = (SELECT id FROM projects WHERE slug = $1)))";

/// `GET /v1/overview` — the figures on the front page.
pub async fn overview(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Overview>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let row = sqlx::query(&format!(
        "SELECT
           count(*) FILTER (WHERE r.started_at > now() - interval '24 hours') AS runs_24h,
           count(*) FILTER (WHERE r.started_at > now() - interval '24 hours'
                              AND r.state = 'failed')                         AS failures_24h,
           count(*) FILTER (WHERE r.chain_ok IS TRUE)                         AS verified,
           count(*) FILTER (WHERE r.chain_ok IS FALSE)                        AS divergences,
           coalesce(sum(r.tokens) FILTER (
             WHERE r.started_at > now() - interval '30 days'), 0)::bigint     AS tokens_30d,
           (SELECT count(*) FROM approvals a
             WHERE a.decided_at IS NULL
               AND ($1::text IS NULL OR a.workflow_slug IN (
                     SELECT w.slug FROM workflows w
                      WHERE w.project_id = (SELECT id FROM projects WHERE slug = $1)))
           ) AS awaiting
         FROM runs r
        WHERE {IN_SCOPE}"
    ))
    .bind(&query.project)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(Overview {
        runs24h: row.get("runs_24h"),
        failures24h: row.get("failures_24h"),
        awaiting_approval: row.get("awaiting"),
        verified: row.get("verified"),
        divergences: row.get("divergences"),
        tokens30d: row.get("tokens_30d"),
    }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hour {
    /// 0 is twenty-three hours ago and 23 is the hour in progress — a position
    /// in the strip, so the browser draws bars rather than parsing timestamps.
    pub hour: i64,
    pub total: i64,
    pub failed: i64,
}

/// `GET /v1/overview/activity` — runs per hour over the last day.
///
/// Every hour, including the quiet ones: a strip that omits the hours nothing
/// happened in is a strip that lies about the shape of a day.
pub async fn activity(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Vec<Hour>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!(
        "WITH spans AS (
           SELECT generate_series(
                    date_trunc('hour', now()) - interval '23 hours',
                    date_trunc('hour', now()),
                    interval '1 hour'
                  ) AS start
         )
         SELECT row_number() OVER (ORDER BY s.start) - 1        AS hour,
                count(r.id)                                     AS total,
                count(r.id) FILTER (WHERE r.state = 'failed')   AS failed
           FROM spans s
           LEFT JOIN runs r
             ON r.started_at >= s.start
            AND r.started_at <  s.start + interval '1 hour'
            AND {IN_SCOPE}
          GROUP BY s.start
          ORDER BY s.start"
    ))
    .bind(&query.project)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.iter()
            .map(|r| Hour {
                hour: r.get("hour"),
                total: r.get("total"),
                failed: r.get("failed"),
            })
            .collect(),
    ))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Used {
    pub used: i64,
    /// Zero means unmetered — a plan somebody negotiated, not a plan of none.
    pub limit: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantLimits {
    pub concurrency: Used,
    pub runs_this_month: Used,
    pub retention_days: i64,
    pub max_run_minutes: i64,
    pub max_step_payload_mb: i64,
    pub max_steps: i64,
}

/// `GET /v1/org/limits` — what the plan allows, and where this month stands.
///
/// The two `used` figures are counted rather than kept: a counter and the rows
/// it claims to count can disagree, and eventually will.
pub async fn limits(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<TenantLimits>> {
    auth.require(Scope::Read)?;
    let org = auth.org_id();

    let standing = trazium_runtime::quota::standing(&pool, org)
        .await
        .map_err(|e| ApiError::Server(e.to_string()))?;
    let (running, _queued, concurrency) = trazium_runtime::queue::slots(&pool, org)
        .await
        .map_err(|e| ApiError::Server(e.to_string()))?;

    let mut tx = db::tenant_tx(&pool, &org.to_string()).await?;
    let row = sqlx::query(
        "SELECT retention_days, max_run_minutes, max_step_payload_mb, max_steps
           FROM tenant_limits WHERE org_id = $1",
    )
    .bind(org)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    /* Defaults matching the table's own, for an organisation whose row has not
    been written yet. The alternative is a screen that says the plan is zero of
    everything on the day somebody signs up. */
    let (retention, minutes, payload_mb, steps) = match &row {
        Some(r) => (
            r.get::<i32, _>("retention_days") as i64,
            r.get::<i32, _>("max_run_minutes") as i64,
            r.get::<i32, _>("max_step_payload_mb") as i64,
            r.get::<i32, _>("max_steps") as i64,
        ),
        None => (90, 30, 10, 500),
    };

    Ok(Json(TenantLimits {
        concurrency: Used {
            used: running,
            limit: concurrency as i64,
        },
        runs_this_month: Used {
            used: standing.used,
            limit: standing.allowed,
        },
        retention_days: retention,
        max_run_minutes: minutes,
        max_step_payload_mb: payload_mb,
        max_steps: steps,
    }))
}
