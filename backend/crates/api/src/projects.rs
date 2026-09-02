//! `/v1/projects` — the unit of ownership.
//!
//! A project files workflows and grants people a role in them. The grant
//! narrows and never widens: a project role decides what somebody may do
//! *within* the project, and the organisation role still bounds it, so filing
//! a workflow under a project can never hand anybody a power their membership
//! did not already carry. (Enforcing that narrowing is F-130's job; this
//! module records the grants it will read.)
//!
//! The slug is identity and never follows a rename. It is in bookmarks, in
//! links an auditor filed and in the scope the application remembers between
//! visits — a slug that drifted with the name would break all three quietly,
//! which is the failure that has no error message.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
    workflows::slugify,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub member_id: Uuid,
    pub role: String,
    /// How the organisation describes the person ("Tech lead"). Decides
    /// nothing; a permission model has no place encoding it, and a reader
    /// still needs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    /// What the project is about, in the organisation's own words. Free text
    /// rather than a closed list: every company groups its work differently.
    pub tag: String,
    pub members: Vec<Grant>,
    /// Who answers for this project. Always one of `members`.
    pub owner_id: Option<Uuid>,
    /// Workflow slugs filed under this project.
    pub workflows: Vec<String>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

const SELECT: &str = "
    SELECT p.id, p.slug, p.name, p.description, p.tag, p.owner_id,
           p.created_by, p.created_at, p.updated_by, p.updated_at,
           coalesce(
             (SELECT jsonb_agg(jsonb_build_object(
                       'memberId', pm.user_id, 'role', pm.role::text, 'title', pm.title)
                       ORDER BY pm.user_id)
                FROM project_members pm WHERE pm.project_id = p.id),
             '[]'::jsonb
           ) AS members,
           coalesce(
             (SELECT array_agg(w.slug ORDER BY w.slug)
                FROM workflows w WHERE w.project_id = p.id),
             ARRAY[]::text[]
           ) AS workflows
      FROM projects p";

fn row_to_project(r: &sqlx::postgres::PgRow) -> Project {
    Project {
        id: r.get("id"),
        slug: r.get("slug"),
        name: r.get("name"),
        description: r.get("description"),
        tag: r.get("tag"),
        members: serde_json::from_value(r.get("members")).unwrap_or_default(),
        owner_id: r.get("owner_id"),
        workflows: r.get("workflows"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
        updated_by: r.get("updated_by"),
        updated_at: r.get("updated_at"),
    }
}

/// `GET /v1/projects`
pub async fn list(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Vec<Project>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!("{SELECT} ORDER BY p.name"))
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_project).collect()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProject {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tag: String,
    /// The people it starts with. The first is its owner, unless one is named.
    #[serde(default)]
    pub members: Vec<Grant>,
    #[serde(default)]
    pub owner_id: Option<Uuid>,
}

/// `POST /v1/projects`
pub async fn create(
    State(pool): State<PgPool>,
    auth: Principal,
    Json(input): Json<NewProject>,
) -> ApiResult<impl IntoResponse> {
    auth.require(Scope::Admin)?;

    let name = input.name.trim();
    let slug = slugify(name)
        .ok_or_else(|| ApiError::BadRequest("a name needs at least one letter or digit".into()))?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let taken: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    if taken > 0 {
        return Err(ApiError::Conflict(format!("{slug} already exists")));
    }

    let owner = input
        .owner_id
        .or(input.members.first().map(|g| g.member_id));
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO projects (org_id, slug, name, description, tag, owner_id,
                               created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7) RETURNING id",
    )
    .bind(auth.org_id())
    .bind(&slug)
    .bind(name)
    .bind(input.description.trim())
    .bind(input.tag.trim())
    .bind(owner)
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;

    write_members(&mut tx, auth.org_id(), id, &input.members).await?;

    let row = sqlx::query(&format!("{SELECT} WHERE p.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(row_to_project(&row))))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub tag: Option<String>,
    /// Present and null clears it; absent leaves it alone.
    #[serde(default, deserialize_with = "double_option")]
    pub owner_id: Option<Option<Uuid>>,
    /// The workflows filed here, as the whole set. Anything left out stops
    /// being filed — the workflow itself is untouched.
    pub workflows: Option<Vec<String>>,
}

/// Tell "absent" from "present and null", which `Option` alone cannot.
fn double_option<'de, D>(de: D) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(de).map(Some)
}

/// `PATCH /v1/projects/{id}`
///
/// The slug is never derived again: it is what links, bookmarks and the scope
/// the application remembers all point at. Renaming is a label change and
/// never an identity change.
pub async fn update(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
    Json(patch): Json<Patch>,
) -> ApiResult<Json<Project>> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if known == 0 {
        return Err(ApiError::NotFound);
    }

    sqlx::query(
        "UPDATE projects
            SET name        = coalesce($2, name),
                description = coalesce($3, description),
                tag         = coalesce($4, tag),
                owner_id    = CASE WHEN $5 THEN $6 ELSE owner_id END,
                updated_by  = $7,
                updated_at  = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(patch.name.as_deref().map(str::trim))
    .bind(patch.description.as_deref().map(str::trim))
    .bind(patch.tag.as_deref().map(str::trim))
    .bind(patch.owner_id.is_some())
    .bind(patch.owner_id.flatten())
    .bind(auth.actor())
    .execute(&mut *tx)
    .await?;

    if let Some(slugs) = &patch.workflows {
        /* Filed as a whole set: what is not in the list stops being filed. The
        workflow survives — it stops belonging to a project, which is what
        `project_id` being null means and not a deletion of anything. */
        sqlx::query("UPDATE workflows SET project_id = NULL WHERE project_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE workflows SET project_id = $1 WHERE slug = ANY($2)")
            .bind(id)
            .bind(slugs)
            .execute(&mut *tx)
            .await?;
    }

    let row = sqlx::query(&format!("{SELECT} WHERE p.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(row_to_project(&row)))
}

/// `DELETE /v1/projects/{id}` — the workflows survive; they stop being filed.
pub async fn delete(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let gone = sqlx::query("DELETE FROM projects WHERE id = $1")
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

/// `PUT /v1/projects/{id}/members` — the grants, as the whole set.
pub async fn set_members(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
    Json(members): Json<Vec<Grant>>,
) -> ApiResult<Json<Project>> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if known == 0 {
        return Err(ApiError::NotFound);
    }

    write_members(&mut tx, auth.org_id(), id, &members).await?;

    /* An owner who is no longer a member is not an owner. Clearing it beats
    rendering a name the project no longer contains. */
    sqlx::query(
        "UPDATE projects SET owner_id = NULL, updated_by = $2, updated_at = now()
          WHERE id = $1 AND owner_id IS NOT NULL
            AND owner_id NOT IN (SELECT user_id FROM project_members WHERE project_id = $1)",
    )
    .bind(id)
    .bind(auth.actor())
    .execute(&mut *tx)
    .await?;

    let row = sqlx::query(&format!("{SELECT} WHERE p.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(row_to_project(&row)))
}

/// Replace a project's grants.
///
/// A grant for somebody outside the organisation is refused rather than
/// ignored: the foreign key would catch it, but "user not in this
/// organisation" is a sentence the caller can act on and a constraint
/// violation is not.
async fn write_members(
    tx: &mut sqlx::PgConnection,
    org_id: Uuid,
    project_id: Uuid,
    members: &[Grant],
) -> ApiResult<()> {
    sqlx::query("DELETE FROM project_members WHERE project_id = $1")
        .bind(project_id)
        .execute(&mut *tx)
        .await?;

    for grant in members {
        /* Checked here rather than left to the cast, which would answer 500 for
        somebody's typo. The list is `org_role`'s own. */
        if !matches!(
            grant.role.as_str(),
            "owner" | "admin" | "developer" | "auditor"
        ) {
            return Err(ApiError::BadRequest(format!(
                "`{}` is not a role — use owner, admin, developer or auditor",
                grant.role
            )));
        }

        let member: i64 = sqlx::query_scalar("SELECT count(*) FROM org_members WHERE user_id = $1")
            .bind(grant.member_id)
            .fetch_one(&mut *tx)
            .await?;
        if member == 0 {
            return Err(ApiError::BadRequest(format!(
                "{} is not in this organisation",
                grant.member_id
            )));
        }

        sqlx::query(
            "INSERT INTO project_members (project_id, org_id, user_id, role, title)
             VALUES ($1, $2, $3, $4::org_role, $5)",
        )
        .bind(project_id)
        .bind(org_id)
        .bind(grant.member_id)
        .bind(&grant.role)
        .bind(grant.title.as_deref())
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
