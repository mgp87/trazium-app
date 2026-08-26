//! Cron: the trigger that fires when nobody is watching.
//!
//! The expression lives in the definition, versioned with the workflow it
//! belongs to — a schedule is part of how a workflow behaves, and a customer
//! who reviews a diff should see it change. This module is not a second copy of
//! that. It reconciles: it reads what each environment currently points at, and
//! makes the `schedules` table agree.
//!
//! The `schedules` table is 0006's, built for this and left waiting for an
//! engine — nothing here declares a second one.
//!
//! Firing is a claim, not a timer. `app_claim_due_schedule` moves `next_run_at`
//! before it hands the row over, so several processes ticking at the same
//! instant fire a schedule once between them — the same reasoning as the run
//! queue, and the reason neither needs a leader.

use std::{str::FromStr, time::Duration};

use chrono::{DateTime, Utc};
use cron::Schedule;
use sqlx::{PgPool, Row};
use trazium_core::def::Definition;
use uuid::Uuid;

use crate::EngineError;

/// The cron expression a definition's trigger carries, if it has one.
///
/// Seven fields (with seconds and year) is what this parser speaks; five is
/// what people write. A five-field expression is widened rather than rejected,
/// because "0 9 * * *" is what a customer will type and being right about it
/// matters more than being strict.
pub fn cron_of(def: &Definition) -> Option<String> {
    let node = def.nodes.iter().find(|n| n.kind == "trigger.cron")?;
    let raw = node.config.get("cron")?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }

    let widened = match raw.split_whitespace().count() {
        5 => format!("0 {raw} *"),
        6 => format!("{raw} *"),
        _ => raw.to_string(),
    };
    Schedule::from_str(&widened).ok().map(|_| widened)
}

/// When an expression next fires after `after`.
pub fn next_after(cron: &str, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    Schedule::from_str(cron).ok()?.after(&after).next()
}

/// The next few firings, for a screen that promises somebody what will happen.
pub fn upcoming(cron: &str, count: usize) -> Vec<DateTime<Utc>> {
    Schedule::from_str(cron)
        .map(|s| s.upcoming(Utc).take(count).collect())
        .unwrap_or_default()
}

/// Make `schedules` agree with what the environments currently point at.
///
/// Promote a definition that adds a cron trigger and it starts firing; promote
/// one that removes it and it stops. Nothing else has to be told, which is what
/// "the schedule is in the definition" has to mean if it is going to be true.
pub async fn reconcile(pool: &PgPool) -> Result<u64, EngineError> {
    let rows = sqlx::query(
        "SELECT out_org_id, out_workflow, out_env, out_content FROM app_scheduled_refs()",
    )
    .fetch_all(pool)
    .await?;

    let mut live: Vec<(Uuid, String, String, String)> = Vec::new();
    /* Every organisation with a pointer, not only those with a schedule: an org
    whose last cron trigger was just promoted away has nothing in `live`, and
    is exactly the one whose stale row has to go. */
    let mut seen: std::collections::BTreeSet<Uuid> = std::collections::BTreeSet::new();

    for row in rows {
        seen.insert(row.get("out_org_id"));
        let content: serde_json::Value = row.get("out_content");
        let Ok(def) = serde_json::from_value::<Definition>(content) else {
            continue;
        };
        if let Some(cron) = cron_of(&def) {
            live.push((
                row.get("out_org_id"),
                row.get("out_workflow"),
                row.get("out_env"),
                cron,
            ));
        }
    }

    let mut changed = 0;
    for (org_id, workflow, env, cron) in &live {
        let Some(next) = next_after(cron, Utc::now()) else {
            continue;
        };
        /* The expression is updated when it changes, and `next_at` with it —
        but an unchanged schedule keeps the firing it was already waiting
        for, or a reconcile every minute would push it forever. */
        let mut tx = tenant_tx(pool, *org_id).await?;
        let done = sqlx::query(
            "INSERT INTO schedules
                 (org_id, workflow_slug, env_slug, cron, next_run_at, created_by)
             VALUES ($1, $2, $3, $4, $5, 'promotion')
             ON CONFLICT (org_id, workflow_slug, env_slug) DO UPDATE
               SET cron = EXCLUDED.cron,
                   next_run_at = CASE
                     WHEN schedules.cron <> EXCLUDED.cron THEN EXCLUDED.next_run_at
                     ELSE schedules.next_run_at
                   END
             WHERE schedules.cron IS DISTINCT FROM EXCLUDED.cron",
        )
        .bind(org_id)
        .bind(workflow)
        .bind(env)
        .bind(cron)
        .bind(next)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        changed += done.rows_affected();
    }

    // Schedules whose definition no longer has a cron trigger, or whose ref
    // moved to one that does not.
    for org_id in seen {
        let keep: Vec<String> = live
            .iter()
            .filter(|(o, ..)| *o == org_id)
            .map(|(_, w, e, _)| format!("{w}@{e}"))
            .collect();
        let mut tx = tenant_tx(pool, org_id).await?;
        sqlx::query(
            "DELETE FROM schedules
              WHERE org_id = $1 AND (workflow_slug || '@' || env_slug) <> ALL($2)",
        )
        .bind(org_id)
        .bind(&keep)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }

    Ok(changed)
}

/// One due schedule, claimed. `None` when nothing is due.
pub struct Due {
    pub org_id: Uuid,
    pub workflow: String,
    pub env: String,
}

pub async fn claim_due(pool: &PgPool) -> Result<Option<Due>, EngineError> {
    /* The next firing is computed here and written by the claim, so the row is
    already waiting for its next turn before this process does anything with
    it. A process that dies between claiming and starting the run loses that
    one firing — the honest trade for never firing twice, which is the
    failure that would have a customer emailing a candidate twice. */
    let after = Utc::now();
    let row = sqlx::query(
        "SELECT out_org_id, out_workflow, out_env, out_cron
           FROM app_claim_due_schedule($1)",
    )
    .bind(after + chrono::Duration::minutes(1))
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else { return Ok(None) };
    let cron: String = row.get("out_cron");
    let org_id: Uuid = row.get("out_org_id");
    let workflow: String = row.get("out_workflow");
    let env: String = row.get("out_env");

    // Correct the placeholder the claim wrote with what the expression says.
    if let Some(next) = next_after(&cron, after) {
        let mut tx = tenant_tx(pool, org_id).await?;
        sqlx::query(
            "UPDATE schedules SET next_run_at = $4
              WHERE org_id = $1 AND workflow_slug = $2 AND env_slug = $3",
        )
        .bind(org_id)
        .bind(&workflow)
        .bind(&env)
        .bind(next)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }

    Ok(Some(Due {
        org_id,
        workflow,
        env,
    }))
}

/// A transaction bound to one tenant.
///
/// Held in a variable by every caller and committed explicitly. Used inline —
/// `execute(&mut *tenant_tx(..).await?)` — it is a temporary that drops at the
/// end of the statement, which rolls the write back and reports success. That
/// is a very quiet way to lose data.
async fn tenant_tx(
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

/// How often the ticker looks. A schedule is expected to fire within five
/// seconds of its minute, and a second of granularity leaves room for the claim
/// and the enqueue inside that.
pub const TICK: Duration = Duration::from_secs(1);

/// How often the reconciler re-reads what the environments point at. A
/// promotion that changes a schedule takes effect within this, which is fast
/// enough for something a person does a few times a day.
pub const RECONCILE: Duration = Duration::from_secs(30);

#[cfg(test)]
mod tests {
    use super::*;
    use trazium_core::def::Definition;

    fn def(cron: &str) -> Definition {
        Definition::parse(&format!(
            "version: 1\nname: nightly\nnodes:\n  - id: t\n    type: trigger.cron\n    config: {{ cron: \"{cron}\" }}\n"
        ))
        .expect("valid")
    }

    #[test]
    fn five_fields_is_what_people_write() {
        // Every morning at nine, the way a customer types it.
        let widened = cron_of(&def("0 9 * * *")).expect("understood");
        assert_eq!(widened, "0 0 9 * * * *");

        let next = next_after(&widened, Utc::now()).expect("a next firing");
        assert_eq!(next.format("%H:%M:%S").to_string(), "09:00:00");
    }

    #[test]
    fn six_and_seven_fields_pass_through() {
        assert_eq!(cron_of(&def("30 0 9 * * *")).unwrap(), "30 0 9 * * * *");
        assert_eq!(cron_of(&def("0 0 9 * * * *")).unwrap(), "0 0 9 * * * *");
    }

    #[test]
    fn nonsense_is_not_a_schedule() {
        assert_eq!(cron_of(&def("not a cron")), None);
        assert_eq!(cron_of(&def("")), None);

        // And a definition with no cron trigger has no schedule.
        let manual =
            Definition::parse("version: 1\nname: m\nnodes:\n  - id: t\n    type: trigger.manual\n")
                .expect("valid");
        assert_eq!(cron_of(&manual), None);
    }

    #[test]
    fn upcoming_answers_what_a_screen_promises() {
        let every_minute = cron_of(&def("* * * * *")).expect("understood");
        let next = upcoming(&every_minute, 3);
        assert_eq!(next.len(), 3);
        assert!(next[0] < next[1] && next[1] < next[2], "{next:?}");
        assert!(next[0] > Utc::now(), "the next firing is in the future");
    }
}
