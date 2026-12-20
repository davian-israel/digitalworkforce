//! Domain layer: pure business rules, no I/O.
//!
//! Bounded contexts:
//! - `ontology`  — shared kernel: concepts, capabilities and qualification inference
//! - `catalog`   — the digital employees and business functions on sale
//! - `ordering`  — quotes, pricing policy, orders and customers
//! - `workforce` — hired employees and the tasks they accept
//! - `collaboration` — team chat, direct messages, mentions and calls
//! - `audit`     — tamper-evident, hash-chained activity log
//! - `identity`  — passwordless sign-in links and sessions

pub mod audit;
pub mod catalog;
pub mod collaboration;
pub mod identity;
pub mod money;
pub mod ontology;
pub mod ordering;
pub mod workforce;
