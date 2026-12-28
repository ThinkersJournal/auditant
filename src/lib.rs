// SPDX-License-Identifier: MIT OR Apache-2.0

//! auditant: structured events and an append-only, tamper-evident (hash-chained) trail.
//!
//! Slice 1, core only (ROADMAP row 9): one hash per record. Each record's hash covers the previous
//! record's hash and the record's canonical (RFC 8785) JSON bytes. There is deliberately NO second
//! "summary hash" level (ROADMAP row 6).
//!
//! Numbers in a body: canonical JSON numbers are IEEE-754 doubles. A body integer outside
//! -(2^53 - 1)..=(2^53 - 1) is refused ([`Error::UnsafeInteger`]) on append and on verify; store such
//! values as strings. Two decimal spellings of the same double are the same value to the chain.
//!
//! Claims: edits, reorderings and mid-trail deletions are detected by [`verify`]. Not claimed:
//! prevention, tail-truncation detection without an externally held head, authenticity, time,
//! confidentiality, multi-writer safety (see `docs/DESIGN.md` section 4).

// The README's example is compiled and run as a doctest, so it cannot drift from the API.
#![warn(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod chain;
mod checkpoint;
mod dynamic;
mod export;
mod fence;
#[cfg(any(test, feature = "__plain"))]
#[cfg_attr(not(test), allow(dead_code))]
mod plain;
mod store;
mod typed;

pub use chain::{
    ALG_BLAKE3_V1, CONTEXT, Error, Event, GENESIS, MemTrail, Record, next_record, verify,
    verify_segment,
};
pub use checkpoint::{Checkpoint, CheckpointSigner};
pub use dynamic::DynamicEvent;
pub use ed25519_dalek::{SigningKey, VerifyingKey};
pub use export::{Segment, SegmentHeader, segments};
pub use persistant::registry::Endpoint;
pub use store::{Head, SqliteTrail};
pub use typed::typed_event;

/// The plain-file trail is not exported.
///
/// ```compile_fail
/// use auditant::plain::PlainTrail;
/// ```
///
/// Control: a type that is exported resolves the same way.
///
/// ```
/// use auditant::SqliteTrail;
/// ```
///
/// An append returns a `Record`, which is not a `Head`.
///
/// ```compile_fail
/// let mut t = auditant::MemTrail::default();
/// let r = t.emit(auditant::Event {
///     time: "2026-12-26T00:00:00Z".into(),
///     schema: "t/1".into(),
///     key_id: None,
///     body: serde_json::json!({}),
/// }).unwrap().clone();
/// let _h: auditant::Head = r;
/// ```
///
/// Control: the same program compiles when it keeps the `Record`.
///
/// ```
/// let mut t = auditant::MemTrail::default();
/// let r = t.emit(auditant::Event {
///     time: "2026-12-26T00:00:00Z".into(),
///     schema: "t/1".into(),
///     key_id: None,
///     body: serde_json::json!({}),
/// }).unwrap().clone();
/// let _r: auditant::Record = r;
/// ```
#[cfg(doctest)]
struct NotExportedAndNotHead;
