//! The engine: what actually runs a workflow.
//!
//! Run state is a fold over the log, not a column somebody remembers to
//! update. `runs.state` exists so the list is one indexed query, but it is a
//! projection — every transition is an event first, and a run whose projection
//! disagrees with its chain is a bug in the projection, never in the run.
//!
//! That is what makes recovery possible: after a crash, the engine reads which
//! steps already completed and continues from the first that did not. Nothing
//! is replayed, so nothing is done twice.

pub mod actions;
pub mod agent;
pub mod alerts;
pub mod cassette;
pub mod engine;
pub mod events;
pub mod harness;
pub mod llm;
pub mod net;
pub mod notify;
pub mod queue;
pub mod quota;
pub mod retention;
pub mod retrieval;
pub mod sandbox;
pub mod schedule;
pub mod secrets;

use trazium_core::{canon::CanonError, def::DefError, payload::PayloadError};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),

    #[error("{0}")]
    Canon(#[from] CanonError),

    #[error("{0}")]
    Def(#[from] DefError),

    #[error("payload store: {0}")]
    Payload(#[from] PayloadError),

    #[error("{0}")]
    Crypto(#[from] trazium_core::crypto::CryptoError),

    /// The run cannot proceed and it is the definition's fault, not ours —
    /// a node kind this build cannot execute, a branch with nowhere to go.
    #[error("{0}")]
    Unrunnable(String),

    #[error("no run {0}")]
    NotFound(uuid::Uuid),
}
