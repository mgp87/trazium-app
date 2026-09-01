//! `/v1/workflows` — the named container a version belongs to.
//!
//! A definition is immutable and identified by its hash; a *workflow* is the
//! name people say out loud, the thing a ref points at and a run belongs to.
//! The two are deliberately separate: pushing a new version must not create a
//! new workflow, and renaming what a workflow is called must not invent a new
//! history.
//!
//! The container is created by the push, not by a second call. A definition
//! carries a `name`, the slug is that name, and `trazium push` is therefore
//! the whole of "create a workflow" — the file in the repository is the
//! record, and an extra `POST /v1/workflows` before every first push would be
//! a step whose only purpose is to be forgotten in someone's pipeline.
//! [`upsert`] is what the push calls, and [`create`] is the same write for a
//! person starting from an empty canvas rather than a file.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

/// The URL identity of a name.
///
/// Derived once, at creation, and never again: a slug that followed a rename
/// would break every link an auditor filed. Non-ASCII collapses to a
/// separator rather than being transliterated — guessing that `ø` is `o` is a
/// guess, and the customer can name the file whatever they like.
pub fn slugify(name: &str) -> Option<String> {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let slug = out.trim_end_matches('-').to_string();
    (!slug.is_empty()).then_some(slug)
}

/// Which trigger a definition's graph declares, for the list view's badge.
///
/// A workflow with no trigger node is started by hand, which is what `manual`
/// means. A graph with several takes the first that is not manual: the badge
/// answers "how does this thing usually start", and "webhook, and also
/// somebody can press the button" is still a webhook.
pub fn trigger_of(content: &serde_json::Value) -> &'static str {
    let kinds = content
        .get("nodes")
        .and_then(|n| n.as_array())
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|n| n.get("type").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if kinds.contains(&"trigger.webhook") {
        "webhook"
    } else if kinds.contains(&"trigger.cron") {
        "cron"
    } else {
        "manual"
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub trigger: String,
    /// Human counter of draft saves — "revision 12", said out loud. Not a hash
    /// and not a version: the versions are the definitions.
    pub revision: i32,
    /// Environment slug → the hash it points at. Absent environments are
    /// absent keys, because "staging has never had this" is not "staging has
    /// nothing".
    pub refs: serde_json::Value,
    pub runs24h: i64,
    pub failures24h: i64,
    pub last_run_at: Option<DateTime<Utc>>,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

/* The counts are subqueries rather than a join with a GROUP BY: a workflow
that has never run must still appear, and it must appear with zeroes rather
than being dropped by the aggregate. */
const SELECT: &str = "
    SELECT w.slug, w.name, w.description, w.trigger::text AS trigger, w.revision,
           w.updated_by, w.updated_at,
           coalesce(
             (SELECT jsonb_object_agg(r.env_slug, r.def_hash)
                FROM refs r WHERE r.workflow_slug = w.slug),
             '{}'::jsonb
           ) AS refs,
           (SELECT count(*) FROM runs ru
             WHERE ru.workflow_slug = w.slug
               AND ru.started_at > now() - interval '24 hours') AS runs_24h,
           (SELECT count(*) FROM runs ru
             WHERE ru.workflow_slug = w.slug AND ru.state = 'failed'
               AND ru.started_at > now() - interval '24 hours') AS failures_24h,
           (SELECT max(ru.started_at) FROM runs ru
             WHERE ru.workflow_slug = w.slug) AS last_run_at
      FROM workflows w";

fn row_to_workflow(r: &sqlx::postgres::PgRow) -> Workflow {
    Workflow {
        slug: r.get("slug"),
        name: r.get("name"),
        description: r.get("description"),
        trigger: r.get("trigger"),
        revision: r.get("revision"),
        refs: r.get("refs"),
        runs24h: r.get("runs_24h"),
        failures24h: r.get("failures_24h"),
        last_run_at: r.get("last_run_at"),
        updated_by: r.get("updated_by"),
        updated_at: r.get("updated_at"),
    }
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    /// Narrow to one project, by slug. Absent is the whole organisation.
    pub project: Option<String>,
}

/// `GET /v1/workflows` — every workflow, with what is live and how it has run.
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<Vec<Workflow>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!(
        "{SELECT}
         WHERE $1::text IS NULL
            OR w.project_id = (SELECT id FROM projects WHERE slug = $1)
         ORDER BY w.name"
    ))
    .bind(&query.project)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_workflow).collect()))
}

/// `GET /v1/workflows/{slug}`
pub async fn get(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<Workflow>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let row = sqlx::query(&format!("{SELECT} WHERE w.slug = $1"))
        .bind(&slug)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;

    row.map(|r| Json(row_to_workflow(&r)))
        .ok_or(ApiError::NotFound)
}

/// Create the container if it is not there, and keep its label current.
///
/// Called by the push, inside the push's own transaction: a definition that
/// stored and a workflow that did not would be a version nobody can promote.
/// Only the first push names it. The slug is identity and never moves, and the
/// display name is the organisation's to set — a definition's `name` is
/// slug-shaped, so letting every push write it back would quietly turn
/// "Screening" into "screening" the next time anybody deployed. What a later
/// push does update is how the workflow starts, because that is a fact about
/// the graph rather than a label somebody chose.
pub async fn upsert(
    tx: &mut sqlx::PgConnection,
    org_id: uuid::Uuid,
    slug: &str,
    name: &str,
    trigger: &str,
    actor: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, trigger, created_by, updated_by)
         VALUES ($1, $2, $3, $4::trigger_kind, $5, $5)
         ON CONFLICT (org_id, slug) DO UPDATE
            SET trigger = excluded.trigger,
                updated_by = excluded.updated_by,
                updated_at = now()",
    )
    .bind(org_id)
    .bind(slug)
    .bind(name)
    .bind(trigger)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewWorkflow {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub trigger: Option<String>,
    /// The project it files under, by slug. A workflow files under at most one.
    #[serde(default)]
    pub project: Option<String>,
    /// The graph the editor opens with — a template, or nothing at all.
    #[serde(default)]
    pub draft: Option<serde_json::Value>,
}

/// `POST /v1/workflows` — the empty container, for somebody starting in the
/// editor rather than in a repository.
///
/// `409` when the slug is taken. A create that silently adopted an existing
/// workflow would hand somebody a canvas with another team's history behind it.
pub async fn create(
    State(pool): State<PgPool>,
    auth: Principal,
    Json(input): Json<NewWorkflow>,
) -> ApiResult<impl IntoResponse> {
    auth.require(Scope::Write)?;

    let name = input.name.trim();
    let slug = slugify(name)
        .ok_or_else(|| ApiError::BadRequest("a name needs at least one letter or digit".into()))?;
    let trigger = match input.trigger.as_deref() {
        None | Some("manual") => "manual",
        Some("webhook") => "webhook",
        Some("cron") => "cron",
        Some(other) => {
            return Err(ApiError::BadRequest(format!("unknown trigger {other}")));
        }
    };

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let taken: i64 = sqlx::query_scalar("SELECT count(*) FROM workflows WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    if taken > 0 {
        return Err(ApiError::Conflict(format!("{slug} already exists")));
    }

    sqlx::query(
        "INSERT INTO workflows
           (org_id, slug, name, description, trigger, project_id, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5::trigger_kind,
                 (SELECT id FROM projects WHERE slug = $6), $7, $7)",
    )
    .bind(auth.org_id())
    .bind(&slug)
    .bind(name)
    .bind(input.description.trim())
    .bind(trigger)
    .bind(&input.project)
    .bind(auth.actor())
    .execute(&mut *tx)
    .await?;

    if let Some(draft) = &input.draft {
        write_draft(&mut tx, auth.org_id(), &slug, draft, &auth.actor()).await?;
    }

    let row = sqlx::query(&format!("{SELECT} WHERE w.slug = $1"))
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(row_to_workflow(&row))))
}

/// `GET /v1/workflows/{slug}/draft` — the editor's working copy.
///
/// `404` when nothing has been saved: a draft is the one thing here that is
/// not part of the record, and inventing an empty graph would let the editor
/// open a workflow it has never seen as though it had.
pub async fn get_draft(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let content: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT content FROM definition_drafts WHERE workflow_slug = $1")
            .bind(&slug)
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;

    content.map(Json).ok_or(ApiError::NotFound)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub revision: i32,
}

/// `PUT /v1/workflows/{slug}/draft` — save without promoting anything.
///
/// Mutable by design, and the only mutable thing in this product. Nothing is
/// hashed, nothing is versioned and no event is written: a draft is what
/// somebody is still thinking about. It becomes a version when it is pushed.
pub async fn put_draft(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
    Json(content): Json<serde_json::Value>,
) -> ApiResult<Json<Saved>> {
    auth.require(Scope::Write)?;

    if !content.is_object() {
        return Err(ApiError::BadRequest("a draft is a JSON object".into()));
    }

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM workflows WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    if known == 0 {
        return Err(ApiError::NotFound);
    }

    write_draft(&mut tx, auth.org_id(), &slug, &content, &auth.actor()).await?;

    let revision: i32 = sqlx::query_scalar(
        "UPDATE workflows SET revision = revision + 1, updated_by = $2, updated_at = now()
         WHERE slug = $1 RETURNING revision",
    )
    .bind(&slug)
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(Saved { revision }))
}

async fn write_draft(
    tx: &mut sqlx::PgConnection,
    org_id: uuid::Uuid,
    slug: &str,
    content: &serde_json::Value,
    actor: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO definition_drafts (org_id, workflow_slug, content, updated_by)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (org_id, workflow_slug) DO UPDATE
            SET content = excluded.content,
                updated_by = excluded.updated_by,
                updated_at = now()",
    )
    .bind(org_id)
    .bind(slug)
    .bind(content)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_is_the_name_a_url_can_carry() {
        assert_eq!(slugify("Screening"), Some("screening".into()));
        assert_eq!(slugify("CV screening v2"), Some("cv-screening-v2".into()));
        assert_eq!(slugify("  spaced  out  "), Some("spaced-out".into()));
        // A name with nothing a URL can carry is not a name.
        assert_eq!(slugify("···"), None);
        assert_eq!(slugify(""), None);
    }

    #[test]
    fn the_badge_reads_the_graph() {
        let webhook = serde_json::json!({"nodes": [{"type": "trigger.webhook"}]});
        let cron = serde_json::json!({"nodes": [{"type": "trigger.cron"}]});
        let neither = serde_json::json!({"nodes": [{"type": "model.llm"}]});
        assert_eq!(trigger_of(&webhook), "webhook");
        assert_eq!(trigger_of(&cron), "cron");
        assert_eq!(trigger_of(&neither), "manual");
        assert_eq!(trigger_of(&serde_json::json!({})), "manual");
    }
}
