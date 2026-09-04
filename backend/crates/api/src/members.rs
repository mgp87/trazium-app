//! `/v1/members` — who is in this organisation, and what they may do.
//!
//! A role is the whole of a person's authority here: it decides what they can
//! read, what they can change, and whether they can grant either to anybody
//! else. So changing one is a governed act, recorded in the organisation's own
//! chain beside the promotions — "who made this person an admin, and when" is
//! the same kind of question as "who put this version in production", and it
//! deserves the same kind of answer.
//!
//! Two rules the code will not let anybody talk it out of:
//!
//!   - an organisation always has an owner. The last one cannot be demoted or
//!     removed, because an organisation nobody can administer is one where
//!     nothing can ever be granted again;
//!   - only an owner grants ownership. An admin who could promote themselves
//!     is an owner with extra steps, and the difference between the two roles
//!     would be a matter of how long somebody waited.
//!
//! Membership itself is created by signing in (0011), not here — this is where
//! it is changed and ended. An invitation is an identity-provider concern: the
//! person has to exist at WorkOS before they can be in an organisation, and a
//! mail we sent ourselves would produce somebody who signs in belonging to
//! nothing.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use trazium_core::payload::PayloadStore;
use trazium_runtime::events::{NewEvent, append};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
    refs::control_run,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
    /// `active` once they have signed in; `invited` until then.
    pub status: String,
    pub last_active: Option<DateTime<Utc>>,
    pub joined_at: DateTime<Utc>,
}

const COLUMNS: &str = "u.id, u.name, u.email, m.role::text AS role,
     m.status::text AS status, m.last_active_at, m.created_at";

fn row_to_member(r: &sqlx::postgres::PgRow) -> Member {
    Member {
        id: r.get("id"),
        name: r.get("name"),
        email: r.get("email"),
        role: r.get("role"),
        status: r.get("status"),
        last_active: r.get("last_active_at"),
        joined_at: r.get("created_at"),
    }
}

/// `GET /v1/members` — everybody in this organisation.
///
/// `read`, not `admin`: who your colleagues are and what they may do is not a
/// secret from them, and a list only an owner can open is a list nobody checks.
pub async fn list(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Vec<Member>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM org_members m JOIN users u ON u.id = m.user_id
          ORDER BY m.created_at"
    ))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_member).collect()))
}

#[derive(Debug, Deserialize)]
pub struct RoleChange {
    pub role: String,
}

const ROLES: [&str; 4] = ["owner", "admin", "developer", "auditor"];

/// What a change to somebody's membership is allowed to be.
///
/// Pure, and separate from the handler, because these two rules are the whole
/// of the feature: everything else is a query. A rule that can only be
/// exercised by minting a signed session is a rule nobody checks exhaustively,
/// so it is checked here instead — every combination of who is asking, what
/// they are changing, and whether anybody else holds ownership.
///
/// `actor` is the caller's own role, or `None` for an API key. A key holds
/// `admin` without being anybody, which is exactly why it cannot grant
/// ownership: ownership is a person, and a machine credential that could
/// confer it would be a way to become an owner without anybody deciding so.
pub fn may_change(
    actor: Option<&str>,
    current: &str,
    next: &str,
    other_owners: i64,
) -> Result<(), ApiError> {
    if current == next {
        return Ok(());
    }

    /* Ownership moves in either direction only by an owner's hand. An admin
    who could promote themselves would be an owner who waited; one who could
    demote an owner would be an owner who was impatient. */
    if (next == "owner" || current == "owner") && actor != Some("owner") {
        return Err(ApiError::NotOwner);
    }

    /* And an organisation always has one. Losing the last owner leaves nobody
    who can ever grant anything again — including the ownership that would fix
    it, which is what makes this worth refusing rather than warning about. */
    if current == "owner" && other_owners == 0 {
        return Err(ApiError::BadRequest(
            "this is the last owner — make somebody else an owner first, or the \
             organisation would have nobody who can grant anything"
                .into(),
        ));
    }
    Ok(())
}

/// `PATCH /v1/members/{id}` — change what somebody may do.
pub async fn set_role(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(user_id): Path<Uuid>,
    Json(input): Json<RoleChange>,
) -> ApiResult<Json<Member>> {
    auth.require(Scope::Admin)?;
    if !ROLES.contains(&input.role.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "a role is one of {}",
            ROLES.join(", ")
        )));
    }

    let org_id = auth.org_id();
    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;

    let current: Option<String> =
        sqlx::query_scalar("SELECT role::text FROM org_members WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    /* Somebody in another organisation and somebody who does not exist are the
    same answer, because they are the same to a caller who should not be able
    to tell them apart. */
    let Some(current) = current else {
        return Err(ApiError::NotFound);
    };

    if current == input.role {
        // Nothing changed, so nothing is recorded. An event per no-op would
        // make the chain a log of clicks rather than of decisions.
        return reread(&mut tx, user_id).await;
    }

    let actor = actor_role(&mut tx, &auth).await?;
    let others = other_owners(&mut tx, user_id).await?;
    may_change(actor.as_deref(), &current, &input.role, others)?;

    sqlx::query("UPDATE org_members SET role = $2::org_role WHERE user_id = $1")
        .bind(user_id)
        .bind(&input.role)
        .execute(&mut *tx)
        .await?;

    /* In the organisation's own chain, beside the promotions. Who granted this
    authority is the same kind of question as who put a version in production,
    and it gets the same kind of answer. */
    append(
        &mut tx,
        &store,
        org_id,
        NewEvent {
            run_id: control_run(org_id),
            event_type: "member.role_changed".into(),
            actor: auth.actor(),
            node: Some(user_id.to_string()),
            payload: serde_json::json!({
                "user": user_id,
                "from": current,
                "to": input.role,
            }),
        },
    )
    .await?;

    let member = reread(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(member)
}

/// `DELETE /v1/members/{id}` — end a membership.
///
/// The person's own row in `users` stays: every event they wrote names them,
/// and a log that says "deleted user" where an actor used to be is a log that
/// has lost the answer it existed to keep.
pub async fn remove(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(user_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Admin)?;
    let org_id = auth.org_id();

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let current: Option<String> =
        sqlx::query_scalar("SELECT role::text FROM org_members WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(current) = current else {
        return Err(ApiError::NotFound);
    };

    /* Removal is a change to nothing, and the same two rules decide it: an
    owner is removed only by an owner, and never the last one. */
    let actor = actor_role(&mut tx, &auth).await?;
    let others = other_owners(&mut tx, user_id).await?;
    may_change(actor.as_deref(), &current, "removed", others)?;

    sqlx::query("DELETE FROM org_members WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    append(
        &mut tx,
        &store,
        org_id,
        NewEvent {
            run_id: control_run(org_id),
            event_type: "member.removed".into(),
            actor: auth.actor(),
            node: Some(user_id.to_string()),
            payload: serde_json::json!({ "user": user_id, "role": current }),
        },
    )
    .await?;
    tx.commit().await?;

    Ok(Json(serde_json::json!({ "removed": user_id })))
}

/// The caller's own role, or none when a key is calling.
///
/// An API key has scopes rather than a role, so it holds `admin` without being
/// an owner — which is exactly the case the ownership rule has to cover. A key
/// cannot grant ownership, and that is deliberate: ownership is a person.
async fn actor_role(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &Principal,
) -> ApiResult<Option<String>> {
    let Principal::User { user_id, .. } = auth else {
        return Ok(None);
    };
    Ok(
        sqlx::query_scalar("SELECT role::text FROM org_members WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await?,
    )
}

/// How many owners this organisation would still have without this person.
async fn other_owners(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM org_members WHERE role = 'owner' AND user_id <> $1",
    )
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?)
}

async fn reread(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
) -> ApiResult<Json<Member>> {
    let row = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM org_members m JOIN users u ON u.id = m.user_id
          WHERE m.user_id = $1"
    ))
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(Json(row_to_member(&row)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every combination that matters, which is what makes a rule a rule.
    #[test]
    fn ownership_moves_only_by_an_owners_hand() {
        // An owner may grant and revoke it, so long as somebody still holds it.
        assert!(may_change(Some("owner"), "admin", "owner", 1).is_ok());
        assert!(may_change(Some("owner"), "owner", "admin", 1).is_ok());

        // Nobody else may, in either direction.
        for actor in [Some("admin"), Some("developer"), Some("auditor"), None] {
            assert!(
                matches!(
                    may_change(actor, "admin", "owner", 1),
                    Err(ApiError::NotOwner)
                ),
                "{actor:?} must not grant ownership"
            );
            assert!(
                matches!(
                    may_change(actor, "owner", "admin", 1),
                    Err(ApiError::NotOwner)
                ),
                "{actor:?} must not take it away"
            );
        }

        /* A key holds `admin` without being anybody — the case the rule exists
        for. A machine credential that could confer ownership would be a way to
        become an owner without anybody deciding so. */
        assert!(matches!(
            may_change(None, "developer", "owner", 3),
            Err(ApiError::NotOwner)
        ));
    }

    #[test]
    fn the_last_owner_stays() {
        let refused = may_change(Some("owner"), "owner", "admin", 0);
        let Err(ApiError::BadRequest(why)) = refused else {
            panic!("the last owner cannot step down");
        };
        assert!(why.contains("last owner"), "{why}");
        assert!(
            why.contains("make somebody else an owner first"),
            "a refusal that does not say what to do is a wall: {why}"
        );

        // Removal is the same rule: it is a change to nothing.
        assert!(may_change(Some("owner"), "owner", "removed", 0).is_err());
        assert!(may_change(Some("owner"), "owner", "removed", 1).is_ok());

        // With somebody else holding it, stepping down is ordinary.
        assert!(may_change(Some("owner"), "owner", "auditor", 2).is_ok());
    }

    #[test]
    fn everything_else_is_an_ordinary_admin_change() {
        for actor in [Some("owner"), Some("admin"), None] {
            for (from, to) in [
                ("developer", "auditor"),
                ("auditor", "admin"),
                ("admin", "developer"),
                ("developer", "removed"),
            ] {
                assert!(
                    may_change(actor, from, to, 1).is_ok(),
                    "{actor:?}: {from} -> {to}"
                );
            }
        }

        /* A change to the role somebody already holds is not a change. The
        handler records nothing for it, so the rule has nothing to refuse — not
        even for an owner an admin could not otherwise touch. */
        assert!(may_change(Some("admin"), "owner", "owner", 0).is_ok());
    }
}

/* ------------------------------------------------------- the organisation */

#[derive(Debug, Deserialize)]
pub struct OrgPatch {
    /// What the team calls itself. The slug does not follow it: a slug is in
    /// URLs people have bookmarked and in the tokens they have issued, and a
    /// rename is not a reason to break either.
    pub name: String,
}

/// `PATCH /v1/org` — rename the organisation.
///
/// The first name an organisation has is its WorkOS id, because that is the
/// only thing known about it before anybody says otherwise (0011). This is how
/// somebody says otherwise, and it is recorded like any other governed change.
pub async fn rename(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Json(input): Json<OrgPatch>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Admin)?;
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "a name is between 1 and 120 characters".into(),
        ));
    }

    let org_id = auth.org_id();
    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let previous: String = sqlx::query_scalar("SELECT name FROM orgs WHERE id = $1")
        .bind(org_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;

    if previous == name {
        return Ok(Json(serde_json::json!({ "name": previous })));
    }

    sqlx::query("UPDATE orgs SET name = $2 WHERE id = $1")
        .bind(org_id)
        .bind(name)
        .execute(&mut *tx)
        .await?;

    append(
        &mut tx,
        &store,
        org_id,
        NewEvent {
            run_id: control_run(org_id),
            event_type: "org.renamed".into(),
            actor: auth.actor(),
            node: None,
            payload: serde_json::json!({ "from": previous, "to": name }),
        },
    )
    .await?;
    tx.commit().await?;

    Ok(Json(serde_json::json!({ "name": name })))
}

/* ------------------------------------------------------------ permissions

What each role may do, derived from the function that decides it.

This is a projection of `workos::role_allows` rather than a table beside it,
so it cannot drift from what is enforced: the screen showing the rules and
the code applying them are the same rules. It follows that it is read-only —
there is nothing here to write to. Roles become configurable with RBAC
(F-130), which is what would give a stored matrix something to be stored in;
until then a checkbox somebody could tick would change nothing, which is
worse than a row somebody can read. */

/// One thing a person might do, and the scope the API asks for before it.
///
/// The name is the vocabulary of the screen; the scope is the vocabulary of
/// the router. Keeping both in one place is what lets the answer be computed.
const CAPABILITIES: [(&str, Scope); 11] = [
    ("workflow.read", Scope::Read),
    ("workflow.write", Scope::Write),
    ("definition.push", Scope::Write),
    ("env.promote", Scope::Deploy),
    ("env.promote_protected", Scope::Deploy),
    ("secret.write", Scope::Admin),
    ("run.cancel", Scope::Write),
    ("approval.decide", Scope::Write),
    ("member.manage", Scope::Admin),
    ("token.manage", Scope::Admin),
    ("project.manage", Scope::Admin),
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub capability: String,
    /// The scope the API requires. Named so a reader can match a row against
    /// the reference and against a token's scopes.
    pub scope: String,
    pub roles: Vec<String>,
    /// True when an API key cannot do this however it was scoped — some acts
    /// belong to a signed-in person. Minting a key with a key is the one that
    /// matters: a credential that can mint credentials never expires in
    /// practice.
    pub people_only: bool,
    /// True when this is an owner's alone, whatever the scope says. `admin` is
    /// a scope a key can hold without being anybody, which is why granting
    /// ownership is not one of the things it can do.
    pub owner_only: bool,
}

/// `GET /v1/org/permissions` — the rules, as the API applies them.
pub async fn permissions(auth: Principal) -> ApiResult<Json<Vec<Capability>>> {
    auth.require(Scope::Read)?;

    Ok(Json(
        CAPABILITIES
            .iter()
            .map(|(capability, scope)| Capability {
                capability: (*capability).to_string(),
                scope: scope.as_str().to_string(),
                roles: ROLES
                    .iter()
                    .filter(|role| crate::workos::role_allows(role, *scope))
                    .map(|role| (*role).to_string())
                    .collect(),
                people_only: *capability == "token.manage",
                owner_only: false,
            })
            .collect(),
    ))
}

#[cfg(test)]
mod permission_tests {
    use super::*;

    #[test]
    fn the_published_matrix_is_the_enforced_one() {
        /* Every row is recomputed from `role_allows` here, so this test is not
        checking arithmetic — it is checking that the two lists a reader might
        confuse are the same list. A capability whose scope nobody holds would
        be a row of empty cells on the screen and a call nobody can make. */
        for (capability, scope) in CAPABILITIES {
            let granted: Vec<&str> = ROLES
                .iter()
                .copied()
                .filter(|role| crate::workos::role_allows(role, scope))
                .collect();
            assert!(
                granted.contains(&"owner"),
                "{capability}: an owner can do everything, or an organisation \
                 can lock itself out of {capability}"
            );
            assert!(
                !granted.is_empty(),
                "{capability} is a capability no role has, which is a call \
                 nobody can make"
            );
        }
    }

    #[test]
    fn reading_is_the_only_thing_an_auditor_does() {
        let auditor: Vec<&str> = CAPABILITIES
            .iter()
            .filter(|(_, scope)| crate::workos::role_allows("auditor", *scope))
            .map(|(capability, _)| *capability)
            .collect();
        assert_eq!(
            auditor,
            vec!["workflow.read"],
            "an auditor reads the record and writes nothing to it"
        );
    }
}
