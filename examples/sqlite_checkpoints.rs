// SPDX-License-Identifier: MIT OR Apache-2.0
//! A SQLite trail with a signed checkpoint every third record, verified against the public key.
//!
//! Run: `cargo run --example sqlite_checkpoints`. The signing key here is a fixed demo value; a real
//! deployment keeps the key outside the process that writes the trail (the key is never stored).
use auditant::{Event, SigningKey, SqliteTrail};
use serde_json::json;

fn main() {
    let dir = std::env::temp_dir().join(format!("auditant-example-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let trail = SqliteTrail::open(&dir.join("trail.db")).unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);

    for n in 0..7u64 {
        let ev = Event {
            time: format!("2026-12-17T00:00:{n:02}Z"),
            schema: "login/1".into(),
            key_id: None,
            body: json!({"actor": "u1", "outcome": "ok", "n": n}),
        };
        let (rec, cp) = trail
            .emit_checkpointed(ev, 3, "2026-12-17T01:00:00Z", &key)
            .unwrap();
        println!(
            "record {} {}",
            rec.seq,
            if cp.is_some() { "(checkpointed)" } else { "" }
        );
    }

    let latest = trail.latest_checkpoint().unwrap().unwrap();
    // Seven records, a checkpoint every third: records 2 and 5 are checkpointed, so the latest is 5.
    assert_eq!(latest.seq, 5);
    let head_hash = trail.verify_against(&latest, &key.verifying_key()).unwrap();
    assert_eq!(head_hash, Some(trail.head().unwrap().unwrap().hash));
    println!(
        "trail verifies against the checkpoint at record {}",
        latest.seq
    );
    std::fs::remove_dir_all(&dir).ok();
}
