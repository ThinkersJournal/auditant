// SPDX-License-Identifier: MIT OR Apache-2.0
//! Cut a trail into segments, write each as JSON lines, read them back and check that each verifies
//! alone and that they chain to each other.
//!
//! Run: `cargo run --example segments_jsonl`.
use auditant::{Event, MemTrail, Segment, segments};
use serde_json::json;

fn main() {
    let mut trail = MemTrail::default();
    for n in 0..7u64 {
        trail
            .emit(Event {
                time: format!("2026-12-18T00:00:{n:02}Z"),
                schema: "login/1".into(),
                key_id: None,
                body: json!({"actor": "u1", "outcome": "ok", "n": n}),
            })
            .unwrap();
    }

    // Three records per segment: 0-2, 3-5, 6.
    let cut = segments(&trail.records, 3).unwrap();
    let files: Vec<String> = cut.iter().map(|s| s.to_jsonl().unwrap()).collect();
    for (i, f) in files.iter().enumerate() {
        println!("segment {i}: {} lines", f.lines().count());
    }

    // Read them back: `from_jsonl` re-derives and checks everything in the header.
    let back: Vec<Segment> = files
        .iter()
        .map(|f| Segment::from_jsonl(f).unwrap())
        .collect();
    assert!(back[0].starts_trail());
    assert!(back[1].follows(&back[0]) && back[2].follows(&back[1]));
    assert!(!back[2].follows(&back[0])); // a gap does not chain
    println!("segments verify alone and chain to each other");
}
