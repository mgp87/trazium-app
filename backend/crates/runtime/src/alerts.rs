//! Alerting: a standing question about the ledger, asked on a tick.
//!
//! A rule is a metric, a window and a line — "the failure rate over the last
//! fifteen minutes, above ten percent". Every figure it compares is counted
//! from rows somebody can go and look at, in one query per rule, and the
//! sentence delivered names the number and the line so the person reading it
//! at 3am does not have to open anything to know what happened.
//!
//! Firing is recorded twice on purpose. `alert_events` is the operational
//! list the screen renders and somebody acknowledges; `alert.fired` in the
//! organisation's own chain is the evidence, hash-linked like everything else,
//! so "were we told, and when" is answerable a year later by the same `verify`
//! a customer runs on any other run. A notification is a side effect and a side
//! effect can be lost; the chain cannot.
//!
//! **Throttling is the window.** A rule that fired does not fire again until
//! its window has passed, because a metric over fifteen minutes stays over the
//! line for fifteen minutes and an alerter that says so once a tick is an
//! alerter somebody mutes. Delivery failures are logged and never retried into
//! a flood.
//!
//! Nothing here evaluates `spend`. The metric exists in the schema and there is
//! no price catalogue behind it — an alert on money that nothing can compute
//! would be a rule that silently never fires, which is worse than a rule that
//! cannot be created. `/v1/alerts/rules` refuses to make one, and a row from
//! before that check is skipped with a line in the log.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{EngineError, engine::tenant_tx};

/// How often the alerter looks. Below a minute is polling a database to be
/// told what it already told you; above five is an alerter people stop
/// trusting to be timely.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(60);

/// One rule, as the evaluator reads it.
struct Rule {
    id: Uuid,
    org_id: Uuid,
    name: String,
    metric: String,
    threshold: f64,
    window_minutes: i32,
    /// Empty is every workflow, and empty is every environment. An org-wide
    /// rule belongs everywhere rather than nowhere.
    workflows: Vec<String>,
    environments: Vec<String>,
    channel: String,
    target: String,
    last_fired_at: Option<DateTime<Utc>>,
}

/// Evaluate every enabled rule in every organisation, once.
///
/// Returns how many fired. Rules are read across tenants with one query and
/// evaluated one tenant at a time, because the count each rule needs is an RLS
/// question and a cross-tenant aggregate is the bug this schema exists to make
/// impossible.
pub async fn sweep(
    pool: &PgPool,
    store: &trazium_core::payload::PayloadStore,
) -> Result<u64, EngineError> {
    let rows = sqlx::query(
        "SELECT out_id, out_org_id, out_name, out_metric, out_threshold, out_window_minutes,
                out_workflows, out_environments, out_channel, out_target, out_last_fired_at
           FROM app_enabled_alert_rules()",
    )
    .fetch_all(pool)
    .await?;

    let mut fired = 0;
    for row in rows {
        let rule = Rule {
            id: row.get("out_id"),
            org_id: row.get("out_org_id"),
            name: row.get("out_name"),
            metric: row.get("out_metric"),
            threshold: row.get("out_threshold"),
            window_minutes: row.get("out_window_minutes"),
            workflows: row.get("out_workflows"),
            environments: row.get("out_environments"),
            channel: row.get("out_channel"),
            target: row.get("out_target"),
            last_fired_at: row.get("out_last_fired_at"),
        };

        match evaluate(pool, store, &rule).await {
            Ok(true) => fired += 1,
            Ok(false) => {}
            /* One rule's failure is not the sweep's. An organisation whose
            webhook is down should not stop another organisation being told its
            chain diverged. */
            Err(e) => tracing::warn!("alert rule {}: {e}", rule.id),
        }
    }
    Ok(fired)
}

/// Is this rule over its line, and did anybody need telling?
async fn evaluate(
    pool: &PgPool,
    store: &trazium_core::payload::PayloadStore,
    rule: &Rule,
) -> Result<bool, EngineError> {
    if rule.metric == "spend" {
        tracing::info!(
            "alert rule {} asks about spend, which nothing here can compute",
            rule.id
        );
        return Ok(false);
    }

    /* The window is the throttle. A metric over fifteen minutes stays over the
    line for fifteen minutes, and an alerter that says so every tick is one
    people mute — which is the same as having none. */
    let window = chrono::Duration::minutes(rule.window_minutes.max(1) as i64);
    if let Some(last) = rule.last_fired_at
        && Utc::now() - last < window
    {
        return Ok(false);
    }

    let mut tx = tenant_tx(pool, rule.org_id).await?;
    let since = Utc::now() - window;
    let observed = observe(&mut tx, rule, since).await?;

    if observed <= rule.threshold {
        tx.commit().await?;
        return Ok(false);
    }

    /* Twice over the line is a different phone call from just over it. The rule
    carries one number, so the second is derived rather than asked for: one
    threshold to set is one thing to get right. */
    let severity = if observed >= rule.threshold * 2.0 {
        "critical"
    } else {
        "warning"
    };
    let message = describe(rule, observed);

    sqlx::query(
        "INSERT INTO alert_events (org_id, rule_id, severity, message, observed, threshold)
         VALUES ($1, $2, $3::alert_severity, $4, $5::float8::numeric, $6::float8::numeric)",
    )
    .bind(rule.org_id)
    .bind(rule.id)
    .bind(severity)
    .bind(&message)
    .bind(observed)
    .bind(rule.threshold)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE alert_rules SET last_fired_at = now(), fired_count = fired_count + 1
          WHERE id = $1",
    )
    .bind(rule.id)
    .execute(&mut *tx)
    .await?;

    /* The evidence, beside the operational row. A notification can be lost —
    a mail provider down, a webhook returning 500 — and "were we told" has to
    be answerable from something that cannot be. */
    crate::events::append(
        &mut tx,
        store,
        rule.org_id,
        crate::events::NewEvent {
            run_id: trazium_core::event::control_run(rule.org_id),
            event_type: "alert.fired".into(),
            actor: "alerter".into(),
            node: None,
            payload: serde_json::json!({
                "rule": rule.name,
                "rule_id": rule.id,
                "metric": rule.metric,
                "observed": observed,
                "threshold": rule.threshold,
                "window_minutes": rule.window_minutes,
                "severity": severity,
                "channel": rule.channel,
            }),
        },
    )
    .await?;

    tx.commit().await?;

    /* After the commit, never inside it. A transaction held open across an
    HTTP call to somebody else's server is a lock waiting on a stranger. */
    deliver(rule, &message, severity).await;
    Ok(true)
}

/// The figure this rule compares, counted from the rows.
///
/// Every metric is one query with the same two filters — the rule's workflows
/// and its environments, where an empty list means all of them, expressed as
/// `cardinality($n) = 0 OR column = ANY($n)` so one prepared statement covers
/// both cases.
async fn observe(
    tx: &mut sqlx::PgConnection,
    rule: &Rule,
    since: DateTime<Utc>,
) -> Result<f64, EngineError> {
    const SCOPE: &str = "(cardinality($1::text[]) = 0 OR r.workflow_slug = ANY($1))
                     AND (cardinality($2::text[]) = 0 OR r.env_slug = ANY($2))";

    let value: f64 = match rule.metric.as_str() {
        /* A percentage, not a count: "three failures" means something
        different on a Tuesday morning than at four on a Sunday, and the rule
        somebody writes is about the proportion. No runs is a rate of zero
        rather than a division by nothing. */
        "failure_rate" => {
            let row = sqlx::query(&format!(
                "SELECT count(*) AS total,
                        count(*) FILTER (WHERE r.state = 'failed') AS failed
                   FROM runs r
                  WHERE r.started_at >= $3 AND {SCOPE}"
            ))
            .bind(&rule.workflows)
            .bind(&rule.environments)
            .bind(since)
            .fetch_one(&mut *tx)
            .await?;
            let total: i64 = row.get("total");
            let failed: i64 = row.get("failed");
            if total == 0 {
                0.0
            } else {
                failed as f64 * 100.0 / total as f64
            }
        }

        "divergences" => {
            let n: i64 = sqlx::query_scalar(&format!(
                "SELECT count(*) FROM runs r
                  WHERE r.chain_ok IS FALSE AND r.started_at >= $3 AND {SCOPE}"
            ))
            .bind(&rule.workflows)
            .bind(&rule.environments)
            .bind(since)
            .fetch_one(&mut *tx)
            .await?;
            n as f64
        }

        "run_duration_p95" => {
            let ms: i64 = sqlx::query_scalar(&format!(
                "SELECT coalesce(percentile_disc(0.95) WITHIN GROUP (ORDER BY r.duration_ms)
                          FILTER (WHERE r.duration_ms IS NOT NULL), 0)
                   FROM runs r
                  WHERE r.started_at >= $3 AND {SCOPE}"
            ))
            .bind(&rule.workflows)
            .bind(&rule.environments)
            .bind(since)
            .fetch_one(&mut *tx)
            .await?;
            ms as f64
        }

        /* These two are about now rather than about a window: a queue that was
        deep an hour ago and is empty is not a problem, and an approval that has
        been waiting since Friday is exactly one. The window still throttles
        how often it is said. */
        "queue_depth" => {
            let n: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM run_queue q
                   JOIN runs r ON r.id = q.run_id
                  WHERE q.claimed_at IS NULL
                    AND (cardinality($1::text[]) = 0 OR r.workflow_slug = ANY($1))
                    AND (cardinality($2::text[]) = 0 OR r.env_slug = ANY($2))",
            )
            .bind(&rule.workflows)
            .bind(&rule.environments)
            .fetch_one(&mut *tx)
            .await?;
            n as f64
        }

        "approvals_waiting" => {
            let n: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM approvals a
                  WHERE a.decided_at IS NULL
                    AND (cardinality($1::text[]) = 0 OR a.workflow_slug = ANY($1))
                    AND (cardinality($2::text[]) = 0 OR a.env_slug = ANY($2))",
            )
            .bind(&rule.workflows)
            .bind(&rule.environments)
            .fetch_one(&mut *tx)
            .await?;
            n as f64
        }

        other => {
            return Err(EngineError::Unrunnable(format!(
                "unknown alert metric {other}"
            )));
        }
    };

    Ok(value)
}

/// The sentence somebody reads on their phone.
///
/// It carries the number and the line, because an alert that says only "the
/// failure rate is high" makes the reader open a dashboard to learn what it
/// already knew.
fn describe(rule: &Rule, observed: f64) -> String {
    let where_ = match (rule.workflows.as_slice(), rule.environments.as_slice()) {
        ([], []) => String::new(),
        (w, []) => format!(" in {}", w.join(", ")),
        ([], e) => format!(" in {}", e.join(", ")),
        (w, e) => format!(" in {} ({})", w.join(", "), e.join(", ")),
    };

    let (what, unit) = match rule.metric.as_str() {
        "failure_rate" => ("failure rate", "%"),
        "divergences" => ("chains that do not add up", ""),
        "run_duration_p95" => ("p95 run duration", "ms"),
        "queue_depth" => ("runs queued and unclaimed", ""),
        "approvals_waiting" => ("approvals waiting", ""),
        other => (other, ""),
    };

    format!(
        "{}: {what}{where_} is {observed:.1}{unit}, over {:.1}{unit} — over the last {} minutes.",
        rule.name, rule.threshold, rule.window_minutes
    )
}

/// Tell whoever the rule names. Best effort, and never retried.
///
/// A delivery that failed is a line in the log; the firing is already in
/// `alert_events` and in the chain, so nothing is lost by not retrying — and a
/// retry loop against a provider having a bad afternoon is how an alerter turns
/// one incident into two.
async fn deliver(rule: &Rule, message: &str, severity: &str) {
    let sent = match rule.channel.as_str() {
        "slack" => {
            reqwest::Client::new()
                .post(&rule.target)
                .json(&serde_json::json!({ "text": message }))
                .send()
                .await
        }
        "webhook" => {
            reqwest::Client::new()
                .post(&rule.target)
                .json(&serde_json::json!({
                    "rule": rule.name,
                    "metric": rule.metric,
                    "severity": severity,
                    "message": message,
                }))
                .send()
                .await
        }
        "email" => {
            let Ok(api_key) = std::env::var("RESEND_API_KEY") else {
                tracing::info!(
                    "alert {}: no RESEND_API_KEY, so nobody was emailed",
                    rule.id
                );
                return;
            };
            let from = std::env::var("TRAZIUM_MAIL_FROM")
                .unwrap_or_else(|_| "Trazium <notifications@trazium.com>".into());
            reqwest::Client::new()
                .post("https://api.resend.com/emails")
                .header("authorization", format!("Bearer {api_key}"))
                .json(&serde_json::json!({
                    "from": from,
                    "to": [&rule.target],
                    "subject": format!("[{severity}] {}", rule.name),
                    "text": message,
                }))
                .send()
                .await
        }
        other => {
            tracing::warn!("alert {}: unknown channel {other}", rule.id);
            return;
        }
    };

    match sent {
        Ok(res) if res.status().is_success() => {}
        Ok(res) => tracing::warn!(
            "alert {}: {} refused with {}",
            rule.id,
            rule.channel,
            res.status()
        ),
        Err(e) => tracing::warn!("alert {}: {} not reached: {e}", rule.id, rule.channel),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(metric: &str, workflows: &[&str], environments: &[&str]) -> Rule {
        Rule {
            id: Uuid::nil(),
            org_id: Uuid::nil(),
            name: "Screening health".into(),
            metric: metric.into(),
            threshold: 10.0,
            window_minutes: 15,
            workflows: workflows.iter().map(|s| s.to_string()).collect(),
            environments: environments.iter().map(|s| s.to_string()).collect(),
            channel: "slack".into(),
            target: "https://example.invalid".into(),
            last_fired_at: None,
        }
    }

    #[test]
    fn the_message_carries_the_number_and_the_line() {
        let said = describe(&rule("failure_rate", &["screening"], &["prod"]), 42.5);
        assert!(said.contains("Screening health"), "{said}");
        assert!(said.contains("42.5%"), "{said}");
        assert!(
            said.contains("10.0%"),
            "the line, so nobody opens a dashboard to find it: {said}"
        );
        assert!(said.contains("screening (prod)"), "{said}");
        assert!(said.contains("15 minutes"), "{said}");
    }

    #[test]
    fn an_org_wide_rule_says_nothing_about_where() {
        let said = describe(&rule("divergences", &[], &[]), 3.0);
        assert!(!said.contains(" in "), "{said}");
        assert!(said.contains("chains that do not add up"), "{said}");
    }
}
