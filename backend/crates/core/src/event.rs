//! The event, and the link that makes a sequence of them a chain.
//!
//! ```text
//! event_hash = blake3( canon(event) || prev_hash )
//! ```
//!
//! Every field the database stores about an event — except the hashes
//! themselves — is inside `canon(event)`. That is the whole promise: change a
//! byte anywhere, in the row or in the payload it points at, and the recomputed
//! hash stops matching at exactly that `seq`. The payload can live in object
//! storage rather than the row, and it is still covered, because `payload_hash`
//! is one of the hashed fields.
//!
//! `prev_hash` is concatenated rather than being a field of its own so that a
//! run's first event has an unambiguous predecessor: the empty string.
//!
//! Nothing here knows about the execution engine. An event ingested from a
//! customer's LangGraph agent (F-116) chains exactly like one the runtime
//! produced, which is the point of the governance plane.

use chrono::{DateTime, SubsecRound, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::canon::{self, CanonError};

/// The hash a run's first event chains onto.
pub const GENESIS: &str = "";

/// The run every control-plane event of an organisation chains onto.
///
/// Promotions, and in time every other control-plane action (F-133), have no
/// execution to belong to — but a promotion history in an ordinary table is one
/// somebody can edit. Giving them a chain of their own makes them evidence,
/// verifiable by the same `verify` as any execution. Derived from the org id so
/// it is the same run forever with no table to look it up in, and different for
/// every tenant.
pub fn control_run(org_id: Uuid) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("trazium:control:{org_id}").as_bytes(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub org_id: Uuid,
    pub run_id: Uuid,
    pub seq: i64,
    pub event_type: String,
    pub actor: String,
    pub node: Option<String>,
    pub payload_hash: String,
    /// `integer` in the schema: a single payload is capped far below 2 GB.
    pub payload_bytes: i32,
    pub created_at: DateTime<Utc>,
}

impl Event {
    /// The link: this event's hash, given what it follows.
    pub fn chain(&self, prev_hash: &str) -> Result<String, CanonError> {
        let value = serde_json::to_value(self).expect("an Event always serialises");
        let mut bytes = canon::canonicalise(&value)?.into_bytes();
        bytes.extend_from_slice(prev_hash.as_bytes());
        Ok(canon::hash_bytes(&bytes))
    }
}

/// Postgres stores `timestamptz` to the microsecond. A timestamp hashed at
/// nanosecond precision would therefore never match the one read back, and
/// every verify would report a divergence at seq 1 — so the truncation happens
/// once, here, on the way in.
pub fn now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(seq: i64) -> Event {
        Event {
            org_id: Uuid::from_u128(1),
            run_id: Uuid::from_u128(2),
            seq,
            event_type: "run.started".into(),
            actor: "token:ci".into(),
            node: None,
            payload_hash: canon::hash(&json!({"input": 1})).unwrap(),
            payload_bytes: 12,
            created_at: DateTime::from_timestamp(1_760_000_000, 500_000_000)
                .expect("a real instant"),
        }
    }

    #[test]
    fn the_same_event_after_the_same_predecessor_hashes_the_same() {
        assert_eq!(
            event(1).chain(GENESIS).unwrap(),
            event(1).chain(GENESIS).unwrap()
        );
    }

    #[test]
    fn every_field_is_covered() {
        let base = event(1).chain(GENESIS).unwrap();

        let mut moved = event(1);
        moved.seq = 2;
        assert_ne!(base, moved.chain(GENESIS).unwrap(), "seq is covered");

        let mut relabelled = event(1);
        relabelled.event_type = "run.completed".into();
        assert_ne!(base, relabelled.chain(GENESIS).unwrap(), "type is covered");

        let mut impersonated = event(1);
        impersonated.actor = "token:someone-else".into();
        assert_ne!(
            base,
            impersonated.chain(GENESIS).unwrap(),
            "actor is covered"
        );

        let mut retimed = event(1);
        retimed.created_at += chrono::Duration::seconds(1);
        assert_ne!(
            base,
            retimed.chain(GENESIS).unwrap(),
            "the timestamp is covered"
        );

        // The payload itself lives elsewhere; swapping it swaps its hash, and
        // that is inside the event. This is why a tampered blob in object
        // storage is as detectable as a tampered row.
        let mut swapped = event(1);
        swapped.payload_hash = canon::hash(&json!({"input": 2})).unwrap();
        assert_ne!(
            base,
            swapped.chain(GENESIS).unwrap(),
            "the payload is covered"
        );
    }

    #[test]
    fn the_predecessor_is_part_of_the_link() {
        let first = event(1).chain(GENESIS).unwrap();
        let second = event(2).chain(&first).unwrap();
        assert_ne!(
            second,
            event(2).chain(GENESIS).unwrap(),
            "an event lifted out of its chain does not verify in another place"
        );

        /* Cutting event 1 out and re-pointing 2 at genesis is exactly the
        attack this is for: the surviving hash no longer recomputes. */
        let tampered_chain = event(2).chain(GENESIS).unwrap();
        assert_ne!(tampered_chain, second);
    }

    #[test]
    fn timestamps_are_truncated_to_what_postgres_can_store() {
        let t = now();
        assert_eq!(
            t.timestamp_subsec_nanos() % 1_000,
            0,
            "nanoseconds below the microsecond would not survive a round trip"
        );
    }
}
