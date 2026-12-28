// SPDX-License-Identifier: MIT OR Apache-2.0
//! The shortest use: append an event, verify the chain, edit a record, see it detected.
//!
//! Run: `cargo run --example quickstart`.
use auditant::{Event, MemTrail, verify};
use serde_json::json;

#[rustfmt::skip] // keeps the lines on the easyants card short
fn main() {
    let mut trail = MemTrail::default();
    let body = json!({"actor": "u1", "outcome": "ok"});
    let (time, schema) = ("2026-12-18T00:00:00Z".into(), "login/1".into());
    trail.emit(Event { time, schema, key_id: None, body }).unwrap();
    assert!(verify(&trail.records).is_ok());
    // Editing a stored record is detected.
    trail.records[0].body["outcome"] = json!("denied");
    assert!(verify(&trail.records).is_err());
}
