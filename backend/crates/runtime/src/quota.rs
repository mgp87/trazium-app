//! What a plan allows, and what happens as it runs out.
//!
//! The rule this module exists to keep: **never cut a workflow in production by
//! surprise.** A customer whose runs stop at nine in the morning with no notice
//! is a customer who cannot trust the product with anything that matters, and
//! the fact that they were over their plan is not the first thing they will
//! remember about it.
//!
//! So enforcement has three properties, and they are all about timing:
//!
//! **A run that started, finishes.** The quota is checked when a run is
//! created, never while it executes. Being over a limit does not make
//! yesterday's work disappear halfway through.
//!
//! **The warnings come first.** At 80% and at 95% there is an event, and it
//! carries the numbers. Nobody should learn their limit from a refusal.
//!
//! **The refusal says the shape of the problem.** How many runs were used, how
//! many the plan allows, and when the count resets — not "quota exceeded".
//!
//! The state lives in the log rather than in a column. Whether somebody has
//! already been warned this month is answered by looking for the event, which
//! means the warning is itself evidence, cannot be sent twice by two workers
//! racing, and does not need a table that could disagree with the runs.

use chrono::{DateTime, Datelike, TimeZone, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::EngineError;

/// Where a tenant stands against its plan this month.
#[derive(Debug, Clone, Copy)]
pub struct Standing {
    pub used: i64,
    pub allowed: i64,
    /// When the count goes back to zero.
    pub resets: DateTime<Utc>,
}

impl Standing {
    pub fn fraction(&self) -> f64 {
        if self.allowed <= 0 {
            return 0.0;
        }
        self.used as f64 / self.allowed as f64
    }

    pub fn exhausted(&self) -> bool {
        self.allowed > 0 && self.used >= self.allowed
    }

    /// The same standing, counting the run about to be created.
    ///
    /// A threshold is about where a customer *is*, and the run being started
    /// is one they have started. Warning on the count before it means the run
    /// that crosses 80% is the one run that says nothing about it, and every
    /// warning arrives one run late.
    pub fn with_this_one(self) -> Self {
        Self {
            used: self.used + 1,
            ..self
        }
    }

    /// The sentence a person reads when a run is refused.
    ///
    /// Three facts, because a refusal that does not say how far over, out of
    /// what, and until when is a refusal somebody has to open a ticket about.
    pub fn refusal(&self) -> String {
        format!(
            "this organisation has started {} runs this month and its plan allows {}. \
             The count resets on {}. Runs already going are unaffected.",
            self.used,
            self.allowed,
            self.resets.format("%-d %B")
        )
    }
}

/// The first instant of the next calendar month, in UTC.
fn next_month(now: DateTime<Utc>) -> DateTime<Utc> {
    let (year, month) = if now.month() == 12 {
        (now.year() + 1, 1)
    } else {
        (now.year(), now.month() + 1)
    };
    Utc.with_ymd_and_hms(year, month, 1, 0, 0, 0)
        .single()
        .unwrap_or(now)
}

fn month_start(now: DateTime<Utc>) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .single()
        .unwrap_or(now)
}

/// How many runs this organisation has started this month, against its plan.
///
/// Counted from the runs rather than kept in a column: a counter and a table
/// that can disagree eventually will, and "how many runs did we do" is a
/// question whose answer should come from the runs.
pub async fn standing(pool: &PgPool, org_id: Uuid) -> Result<Standing, EngineError> {
    let mut tx = crate::engine::tenant_tx(pool, org_id).await?;
    let standing = standing_in(&mut tx, org_id).await?;
    tx.commit().await?;
    Ok(standing)
}

/// The same answer, inside a caller's transaction.
///
/// Which is how the check before starting a run reads it: counting in the same
/// transaction that inserts means the count cannot be stale by the time the row
/// lands, and two requests racing at the boundary settle in the database rather
/// than in whichever one asked first.
pub async fn standing_in(
    tx: &mut sqlx::PgConnection,
    org_id: Uuid,
) -> Result<Standing, EngineError> {
    let now = Utc::now();

    let used: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE started_at >= $1")
        .bind(month_start(now))
        .fetch_one(&mut *tx)
        .await?;

    let allowed: i32 =
        sqlx::query_scalar("SELECT runs_per_month FROM tenant_limits WHERE org_id = $1")
            .bind(org_id)
            .fetch_optional(&mut *tx)
            .await?
            .unwrap_or(10_000);

    Ok(Standing {
        used,
        allowed: allowed as i64,
        resets: next_month(now),
    })
}

/// The thresholds worth telling somebody about, and what each one means.
///
/// 80% is "plan the conversation"; 95% is "have it today". A third at 100%
/// would be the refusal itself, which says its own piece.
const THRESHOLDS: [(i64, &str); 2] = [
    (
        80,
        "there is a fortnight of this month left in a good month",
    ),
    (95, "runs will start being refused shortly"),
];

/// Warn once per threshold per month, in the organisation's own chain.
///
/// Whether a warning has already gone out is answered by looking for its
/// event. That makes the warning evidence rather than a side effect, stops two
/// workers racing to send the same one, and needs no table that could drift
/// from the runs it describes.
pub async fn warn_if_near(
    pool: &PgPool,
    store: &trazium_core::payload::PayloadStore,
    org_id: Uuid,
    standing: Standing,
) -> Result<Option<i64>, EngineError> {
    let mut tx = crate::engine::tenant_tx(pool, org_id).await?;
    let warned = warn_in(&mut tx, store, org_id, standing).await?;
    tx.commit().await?;
    Ok(warned)
}

/// The same, inside the transaction that created the run which crossed it.
///
/// Atomically with that run, so the warning cannot be written for a run that
/// then failed to be created — and no second connection is needed at the one
/// moment the request is already holding one.
pub async fn warn_in(
    tx: &mut sqlx::PgConnection,
    store: &trazium_core::payload::PayloadStore,
    org_id: Uuid,
    standing: Standing,
) -> Result<Option<i64>, EngineError> {
    let percent = (standing.fraction() * 100.0) as i64;
    let Some((threshold, meaning)) = THRESHOLDS
        .iter()
        .rev()
        .find(|(at, _)| percent >= *at)
        .copied()
    else {
        return Ok(None);
    };

    let control = trazium_core::event::control_run(org_id);
    let month = month_start(Utc::now());

    let already: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
          WHERE run_id = $1 AND event_type = 'quota.warned'
            AND created_at >= $2
            AND (payload->>'threshold')::bigint = $3",
    )
    .bind(control)
    .bind(month)
    .bind(threshold)
    .fetch_one(&mut *tx)
    .await?;

    if already > 0 {
        return Ok(None);
    }

    crate::events::append(
        &mut *tx,
        store,
        org_id,
        crate::events::NewEvent {
            run_id: control,
            event_type: "quota.warned".into(),
            actor: "system".into(),
            node: None,
            payload: json!({
                "threshold": threshold,
                "used": standing.used,
                "allowed": standing.allowed,
                "resets": standing.resets,
                "meaning": meaning,
            }),
        },
    )
    .await?;
    Ok(Some(threshold))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_standing_knows_where_it_is() {
        let resets = Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap();
        let at = |used, allowed| Standing {
            used,
            allowed,
            resets,
        };

        assert!(!at(7_999, 10_000).exhausted());
        assert!(at(10_000, 10_000).exhausted());
        assert!(
            at(10_050, 10_000).exhausted(),
            "over is over — a run that slipped past a race does not reopen the door"
        );

        /* Zero means unmetered rather than "nothing allowed". A plan with no
        cap is a plan somebody negotiated, and reading it as a cap of zero
        would refuse every run they make. */
        assert!(!at(50_000, 0).exhausted());
        assert_eq!(at(50_000, 0).fraction(), 0.0);
    }

    #[test]
    fn a_refusal_says_how_far_over_out_of_what_and_until_when() {
        let said = Standing {
            used: 10_000,
            allowed: 10_000,
            resets: Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap(),
        }
        .refusal();

        assert!(said.contains("10000 runs"), "{said}");
        assert!(said.contains("allows 10000"), "{said}");
        assert!(said.contains("1 October"), "{said}");
        assert!(
            said.contains("already going are unaffected"),
            "the first thing somebody needs to know is whether production just \
             stopped: {said}"
        );
    }

    #[test]
    fn the_month_turns_over_correctly() {
        let december = Utc.with_ymd_and_hms(2026, 12, 14, 9, 30, 0).unwrap();
        assert_eq!(
            next_month(december),
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap(),
            "december rolls the year"
        );
        assert_eq!(
            month_start(december),
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap()
        );

        let february = Utc.with_ymd_and_hms(2026, 2, 28, 23, 59, 0).unwrap();
        assert_eq!(
            next_month(february),
            Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap()
        );
    }

    #[test]
    fn a_warning_fires_at_the_threshold_it_crossed() {
        let resets = Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap();
        let percent = |used: i64| {
            let s = Standing {
                used,
                allowed: 100,
                resets,
            };
            THRESHOLDS
                .iter()
                .rev()
                .find(|(at, _)| (s.fraction() * 100.0) as i64 >= *at)
                .map(|(at, _)| *at)
        };

        assert_eq!(percent(50), None, "half a plan is not news");
        assert_eq!(percent(79), None);
        assert_eq!(percent(80), Some(80));
        assert_eq!(percent(94), Some(80));
        assert_eq!(
            percent(95),
            Some(95),
            "the higher threshold wins, so somebody past 95 is not told about 80"
        );
        assert_eq!(percent(120), Some(95));
    }

    #[test]
    fn a_threshold_counts_the_run_that_crosses_it() {
        let before = Standing {
            used: 79,
            allowed: 100,
            resets: Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap(),
        };
        assert_eq!((before.fraction() * 100.0) as i64, 79, "not yet");
        assert_eq!(
            (before.with_this_one().fraction() * 100.0) as i64,
            80,
            "the run being started is one the customer has started, so it is \
             the one that reports the threshold it crossed"
        );
    }
}
