// SPDX-License-Identifier: MIT OR Apache-2.0
//! The in-memory trail: append events, verify the chain, then see an edit caught at its record.
//!
//! Run: `cargo run --example mem_trail`.
use auditant::{Error, Event, MemTrail, verify};
use serde_json::json;

fn main() {
    let mut trail = MemTrail::default();
    for (n, outcome) in ["ok", "ok", "denied"].into_iter().enumerate() {
        trail
            .emit(Event {
                time: format!("2026-12-18T00:00:0{n}Z"),
                schema: "login/1".into(),
                key_id: None,
                body: json!({"actor": "u1", "outcome": outcome}),
            })
            .unwrap();
    }
    verify(&trail.records).unwrap();
    println!("{} records, chain verifies", trail.records.len());

    // Editing a stored record is detected at that record.
    trail.records[1].body["outcome"] = json!("denied");
    match verify(&trail.records) {
        Err(Error::HashMismatch { seq }) => {
            assert_eq!(seq, 1);
            println!("edit detected at record {seq}");
        }
        other => panic!("expected a hash mismatch, got {other:?}"),
    }
}
