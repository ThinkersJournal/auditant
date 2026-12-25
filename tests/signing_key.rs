// SPDX-License-Identifier: MIT OR Apache-2.0

//! The README sentence on making a signing key: 32 random bytes from the operating system's random
//! source (`rand::random::<[u8; 32]>()`) passed to `SigningKey::from_bytes`.

use auditant::{Error, Event, SigningKey, SqliteTrail};
use serde_json::json;

fn ev(n: u64) -> Event {
    Event {
        time: format!("2026-12-24T00:00:{n:02}Z"),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"n": n}),
    }
}

#[test]
fn a_key_made_as_the_readme_says_signs_a_checkpoint_that_verifies() {
    let key = SigningKey::from_bytes(&rand::random::<[u8; 32]>());
    let dir = tempfile::tempdir().unwrap();
    let trail = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    let mut last = None;
    for n in 0..3 {
        let (_r, cp) = trail
            .emit_checkpointed_fenced(ev(n), 3, "2026-12-24T01:00:00Z", &key, 1)
            .unwrap();
        last = cp;
    }
    let cp = last.expect("the third record (seq 2) is a multiple of 3");
    assert_eq!(cp.seq, 2);
    let head = trail.head().unwrap().unwrap().hash;
    assert_eq!(
        trail.verify_against(&cp, &key.verifying_key()).unwrap(),
        Some(head)
    );
    // Control: a second key made the same way is a different key and does not verify it.
    let other = SigningKey::from_bytes(&rand::random::<[u8; 32]>());
    assert_ne!(key.to_bytes(), other.to_bytes());
    assert_eq!(
        trail
            .verify_against(&cp, &other.verifying_key())
            .unwrap_err(),
        Error::BadSignature
    );
}
