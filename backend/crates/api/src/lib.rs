//! The api as a library, so the integration tests can reach the same database
//! helpers the binary uses. The binary is `main.rs` and is three lines of
//! wiring on top of this.

pub mod db;
