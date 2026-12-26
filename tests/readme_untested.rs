// SPDX-License-Identifier: MIT OR Apache-2.0
//! README claims that had no test: one test each, with a control.
use auditant::{Checkpoint, DynamicEvent, Error, Event, MemTrail, SqliteTrail, typed_event};
use redactant::{Context, Redact};
use serde_json::json;

#[derive(Redact)]
struct Big {
    #[redact(keep)]
    id: u64,
}

#[test]
fn a_kept_u64_field_in_a_typed_event_above_2_pow_53_is_refused() {
    let mut t = MemTrail::default();
    let ok = Big {
        id: 9_007_199_254_740_991,
    };
    t.emit(typed_event("2026-12-26T00:00:00Z", &ok, &Context::without_key()).unwrap())
        .unwrap();
    let big = Big {
        id: 9_007_199_254_740_992,
    };
    let e = t.emit(typed_event("2026-12-26T00:00:01Z", &big, &Context::without_key()).unwrap());
    assert!(matches!(e, Err(Error::UnsafeInteger { .. })), "{e:?}");
}

#[test]
fn keep_stores_whatever_value_it_is_given_without_checking_it() {
    let ev = DynamicEvent::new("t/1", &Context::without_key())
        .keep("password", "hunter2")
        .build("2026-12-26T00:00:00Z")
        .unwrap();
    let mut t = MemTrail::default();
    t.emit(ev).unwrap();
    assert!(t.records[0].body.to_string().contains("hunter2"));
}

#[test]
fn a_checkpoint_kept_beside_the_trail_can_be_removed_by_whoever_can_write_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    let key = ed25519_dalek::SigningKey::from_bytes(&[3u8; 32]);
    for i in 0..2u64 {
        t.emit_checkpointed(
            Event {
                time: format!("2026-12-26T00:00:{i:02}Z"),
                schema: "t/1".into(),
                key_id: None,
                body: json!({"n": i}),
            },
            2,
            "2026-12-26T01:00:00Z",
            &key,
        )
        .unwrap();
    }
    let cp: Checkpoint = t
        .latest_checkpoint()
        .unwrap()
        .expect("control: one is stored");
    t.raw().delete(&format!("ck/{:020}", cp.seq)).unwrap();
    assert_eq!(t.latest_checkpoint().unwrap(), None);
}
