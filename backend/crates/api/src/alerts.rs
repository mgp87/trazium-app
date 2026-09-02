//! `/v1/alerts` — standing questions about the ledger, and their answers.
//!
//! A rule is a metric, a window, a line and somewhere to say so. The evaluator
//! lives in `trazium_runtime::alerts` and runs on the same tick as the
//! scheduler; this module is how rules are written down and how firings are
//! read back.
//!
//! Every change to a rule is an event in the organisation's own chain, beside
//! the promotions — `alert.rule.created`, `.updated`, `.deleted`, each naming
//! the actor. "Who turned off the divergence alert, and when" is a question
//! whose answer must not be a row somebody could edit, because the reason to
//! ask it is that something went unnoticed.
//!
//! ponytail: the rules are rows rather than pushed definitions. F-112's
//! everything-as-code half — `kind: alert_rule` YAML, canonical, promoted by
//! ref — is what `alert_rules.def_hash` is waiting for; the column is already
//! there and nullable, and this module writes the null. What is here is the
//! part with the operational value: rules that exist, get evaluated, fire and
//! deliver, with the change history already in the chain.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use std::sync::Arc;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

/// The metrics an alert can ask about, and what each one counts.
///
/// `spend` is in the schema's enum and deliberately not here. Nothing in this
/// product knows what a model costs until billing brings a price list with an
/// effective date, so a rule about money would be one that never fires — a
/// silence indistinguishable from everything being fine, which is the worst
/// thing an alerter can produce.
const METRICS: [&str; 5] = [
    "failure_rate",
    "divergences",
    "run_duration_p95",
    "queue_depth",
    "approvals_waiting",
];

const CHANNELS: [&str; 3] = ["email", "slack", "webhook"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: Uuid,
    pub name: String,
    pub metric: String,
    pub threshold: f64,
    pub window_minutes: i32,
    /// Empty means every workflow, and empty means every environment.
    pub workflows: Vec<String>,
    pub environments: Vec<String>,
    pub channel: String,
    pub target: String,
    pub enabled: bool,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub last_fired_at: Option<DateTime<Utc>>,
    pub fired_count: i32,
}

/* One column list, used by the reads and by the `RETURNING` of the writes, so
a rule looks the same whichever call produced it. It cannot be a CTE followed
by a select: a data-modifying CTE and the query around it see the same snapshot,
so the select would find nothing the insert had just written. */
const COLUMNS: &str = "id, name, metric::text AS metric, threshold::float8 AS threshold,
           window_minutes, workflows, environments, channel::text AS channel,
           target, enabled, created_by, created_at, last_fired_at, fired_count";

fn row_to_rule(r: &sqlx::postgres::PgRow) -> Rule {
    Rule {
        id: r.get("id"),
        name: r.get("name"),
        metric: r.get("metric"),
        threshold: r.get("threshold"),
        window_minutes: r.get("window_minutes"),
        workflows: r.get("workflows"),
        environments: r.get("environments"),
        channel: r.get("channel"),
        target: r.get("target"),
        enabled: r.get("enabled"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
        last_fired_at: r.get("last_fired_at"),
        fired_count: r.get("fired_count"),
    }
}

/// `GET /v1/alerts/rules`
///
/// A project scope narrows to rules naming its workflows — and keeps every
/// org-wide rule, which names none. Filtering those out would hide the
/// divergence alert from exactly the project that needed to see it.
pub async fn list_rules(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<crate::usage::ScopeQuery>,
) -> ApiResult<Json<Vec<Rule>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM alert_rules
          WHERE $1::text IS NULL
             OR cardinality(workflows) = 0
             OR workflows && (SELECT coalesce(array_agg(w.slug), ARRAY[]::text[])
                                FROM workflows w
                               WHERE w.project_id = (SELECT id FROM projects WHERE slug = $1))
          ORDER BY name"
    ))
    .bind(&query.project)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_rule).collect()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRule {
    pub name: String,
    pub metric: String,
    pub threshold: f64,
    pub window_minutes: i32,
    #[serde(default)]
    pub workflows: Vec<String>,
    #[serde(default)]
    pub environments: Vec<String>,
    pub channel: String,
    /// An address, a Slack incoming-webhook URL, or a URL to POST to.
    pub target: String,
}

fn check(metric: &str, channel: &str, window_minutes: i32, target: &str) -> ApiResult<()> {
    if !METRICS.contains(&metric) {
        return Err(ApiError::BadRequest(format!(
            "`{metric}` is not a metric this build can evaluate — one of {}",
            METRICS.join(", ")
        )));
    }
    if !CHANNELS.contains(&channel) {
        return Err(ApiError::BadRequest(format!(
            "`{channel}` is not a channel — one of {}",
            CHANNELS.join(", ")
        )));
    }
    /* The window is also the throttle, so a zero would mean "tell me every
    tick for as long as this is true", which is how somebody ends up muting the
    alerter that was right. */
    if window_minutes < 1 {
        return Err(ApiError::BadRequest(
            "a window is at least one minute".into(),
        ));
    }
    if target.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "a rule needs somewhere to say it".into(),
        ));
    }
    Ok(())
}

/// `POST /v1/alerts/rules`
pub async fn create_rule(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Json(input): Json<NewRule>,
) -> ApiResult<impl IntoResponse> {
    auth.require(Scope::Admin)?;
    check(
        &input.metric,
        &input.channel,
        input.window_minutes,
        &input.target,
    )?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let row = sqlx::query(&format!(
        "INSERT INTO alert_rules
           (org_id, name, metric, threshold, window_minutes, workflows,
            environments, channel, target, created_by)
         VALUES ($1, $2, $3::alert_metric, $4::float8::numeric, $5, $6, $7,
                 $8::alert_channel, $9, $10)
         RETURNING {COLUMNS}"
    ))
    .bind(auth.org_id())
    .bind(input.name.trim())
    .bind(&input.metric)
    .bind(input.threshold)
    .bind(input.window_minutes)
    .bind(&input.workflows)
    .bind(&input.environments)
    .bind(&input.channel)
    .bind(input.target.trim())
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;

    let rule = row_to_rule(&row);
    record(&mut tx, &store, &auth, "created", &rule, None).await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(rule)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePatch {
    pub name: Option<String>,
    pub threshold: Option<f64>,
    pub window_minutes: Option<i32>,
    pub enabled: Option<bool>,
    pub target: Option<String>,
}

/// `PATCH /v1/alerts/rules/{id}` — retune it, or silence it.
///
/// Silencing is the change most worth recording: an alert nobody hears is
/// indistinguishable from an alert that never fired, and the event names who
/// made it so.
pub async fn update_rule(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(id): Path<Uuid>,
    Json(patch): Json<RulePatch>,
) -> ApiResult<Json<Rule>> {
    auth.require(Scope::Admin)?;
    if let Some(minutes) = patch.window_minutes
        && minutes < 1
    {
        return Err(ApiError::BadRequest(
            "a window is at least one minute".into(),
        ));
    }

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let before = sqlx::query(&format!("SELECT {COLUMNS} FROM alert_rules WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .map(|r| row_to_rule(&r))
        .ok_or(ApiError::NotFound)?;

    let row = sqlx::query(&format!(
        "UPDATE alert_rules
            SET name           = coalesce($2, name),
                threshold      = coalesce($3::float8::numeric, threshold),
                window_minutes = coalesce($4, window_minutes),
                enabled        = coalesce($5, enabled),
                target         = coalesce($6, target)
          WHERE id = $1
          RETURNING {COLUMNS}"
    ))
    .bind(id)
    .bind(patch.name.as_deref().map(str::trim))
    .bind(patch.threshold)
    .bind(patch.window_minutes)
    .bind(patch.enabled)
    .bind(patch.target.as_deref().map(str::trim))
    .fetch_one(&mut *tx)
    .await?;

    let rule = row_to_rule(&row);
    record(&mut tx, &store, &auth, "updated", &rule, Some(&before)).await?;
    tx.commit().await?;

    Ok(Json(rule))
}

/// `DELETE /v1/alerts/rules/{id}` — the firings it produced survive it.
pub async fn delete_rule(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rule = sqlx::query(&format!("SELECT {COLUMNS} FROM alert_rules WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .map(|r| row_to_rule(&r))
        .ok_or(ApiError::NotFound)?;

    record(&mut tx, &store, &auth, "deleted", &rule, None).await?;
    sqlx::query("DELETE FROM alert_rules WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// The change, in the organisation's own chain.
///
/// Same control-plane run the promotions use, so a rule's history verifies
/// with the same `verify` and sits beside the deploys it was watching for.
async fn record(
    tx: &mut sqlx::PgConnection,
    store: &PayloadStore,
    auth: &Principal,
    what: &str,
    rule: &Rule,
    before: Option<&Rule>,
) -> ApiResult<()> {
    let mut payload = serde_json::json!({
        "rule": rule.name,
        "rule_id": rule.id,
        "metric": rule.metric,
        "threshold": rule.threshold,
        "window_minutes": rule.window_minutes,
        "enabled": rule.enabled,
        "channel": rule.channel,
    });
    if let Some(before) = before {
        /* What it was, beside what it is. A reader asking why an alert stopped
        arriving needs the previous line, not only the current one. */
        payload["from"] = serde_json::json!({
            "threshold": before.threshold,
            "window_minutes": before.window_minutes,
            "enabled": before.enabled,
        });
    }

    trazium_runtime::events::append(
        tx,
        store,
        auth.org_id(),
        trazium_runtime::events::NewEvent {
            run_id: crate::refs::control_run(auth.org_id()),
            event_type: format!("alert.rule.{what}"),
            actor: auth.actor(),
            node: None,
            payload,
        },
    )
    .await
    .map_err(|e| ApiError::Server(e.to_string()))?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Firing {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub rule_name: String,
    pub severity: String,
    pub message: String,
    pub observed: f64,
    pub threshold: f64,
    pub run_id: Option<Uuid>,
    pub fired_at: DateTime<Utc>,
    pub acknowledged_by: Option<String>,
}

/// `GET /v1/alerts/events` — what fired, newest first.
pub async fn list_events(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<Vec<Firing>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT e.id, e.rule_id, r.name AS rule_name, e.severity::text AS severity,
                e.message, e.observed::float8 AS observed, e.threshold::float8 AS threshold,
                e.run_id, e.fired_at, e.acknowledged_by
           FROM alert_events e
           JOIN alert_rules r ON r.id = e.rule_id
          ORDER BY e.fired_at DESC
          LIMIT 200",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.iter()
            .map(|r| Firing {
                id: r.get("id"),
                rule_id: r.get("rule_id"),
                rule_name: r.get("rule_name"),
                severity: r.get("severity"),
                message: r.get("message"),
                observed: r.get("observed"),
                threshold: r.get("threshold"),
                run_id: r.get("run_id"),
                fired_at: r.get("fired_at"),
                acknowledged_by: r.get("acknowledged_by"),
            })
            .collect(),
    ))
}

/// `POST /v1/alerts/events/{id}/ack` — somebody has this.
///
/// Acknowledging is not deleting: the firing stays, and who picked it up is
/// beside it. A list that empties when somebody looks at it is a list nobody
/// can review afterwards.
pub async fn acknowledge(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Write)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let changed = sqlx::query(
        "UPDATE alert_events SET acknowledged_by = $2
          WHERE id = $1 AND acknowledged_by IS NULL",
    )
    .bind(id)
    .bind(auth.actor())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;

    if changed == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/alerts/events/ack` — everything currently unread.
///
/// One call rather than one per row: the state after reading a page of
/// firings is "I have seen these", and asking somebody to click twelve times
/// to say so is how a list stops being maintained.
pub async fn acknowledge_all(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Write)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let done =
        sqlx::query("UPDATE alert_events SET acknowledged_by = $1 WHERE acknowledged_by IS NULL")
            .bind(auth.actor())
            .execute(&mut *tx)
            .await?
            .rows_affected();
    tx.commit().await?;

    Ok(Json(serde_json::json!({ "acknowledged": done })))
}

/// `DELETE /v1/alerts/events/{id}` — remove one from the list.
///
/// The list is operational and clearing it loses nothing that matters: every
/// firing is also `alert.fired` in the organisation's chain, which is
/// append-only and cannot be tidied away from here.
pub async fn delete_event(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Write)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let gone = sqlx::query("DELETE FROM alert_events WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;

    if gone == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /v1/alerts/events` — clear the list. The rules are untouched.
pub async fn clear_events(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Write)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let gone = sqlx::query("DELETE FROM alert_events")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;

    Ok(Json(serde_json::json!({ "deleted": gone })))
}
