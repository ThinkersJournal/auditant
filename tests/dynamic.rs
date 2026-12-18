// SPDX-License-Identifier: MIT OR Apache-2.0
use auditant::*;
use redactant::{Context, FingerprintKey};
use serde_json::json;

const SECRET: &str = "CANARY-DYN-9042";

#[test]
fn only_a_kept_value_reaches_the_stored_bytes() {
    let key = FingerprintKey::new(&[7u8; 32]).unwrap();
    let cx = Context::with_key(&key).with_key_id("k1");
    let ev = DynamicEvent::new("login/1", &cx)
        .keep("role", "admin")
        .fingerprint("email", SECRET.as_bytes())
        .redact("password")
        .build("2026-12-17T00:00:00Z")
        .unwrap();
    let mut t = MemTrail::default();
    t.emit(ev).unwrap();
    verify(&t.records).unwrap();
    let stored = serde_json::to_string(&t.records).unwrap();
    assert!(!stored.contains(SECRET), "canary leaked");
    assert!(stored.contains("admin")); // control: a kept value is visible, so the scan can see one
    let f = &t.records[0].body["fields"];
    assert_eq!(f["role"], json!({"d": "kept", "v": "admin"}));
    assert_eq!(f["email"]["d"], "fp");
    assert_eq!(f["password"], json!({"d": "redacted"}));
    assert_eq!(t.records[0].schema, "login/1");
    assert_eq!(t.records[0].key_id.as_deref(), Some("k1"));
    // the same data under the same key gives the same tag; other data does not
    let again = DynamicEvent::new("login/1", &cx)
        .fingerprint("email", SECRET.as_bytes())
        .fingerprint("other", b"something else")
        .build("2026-12-17T00:00:00Z")
        .unwrap();
    assert_eq!(again.body["fields"]["email"], f["email"]);
    assert_ne!(again.body["fields"]["other"], f["email"]);
}

#[test]
fn without_a_key_a_fingerprint_fails_closed_to_redacted() {
    let ev = DynamicEvent::new("x/1", &Context::without_key())
        .fingerprint("email", SECRET.as_bytes())
        .build("2026-12-17T00:00:00Z")
        .unwrap();
    assert_eq!(ev.body["fields"]["email"], json!({"d": "redacted"}));
    assert!(!ev.body.to_string().contains(SECRET));
}

#[test]
fn flipping_a_disposition_after_the_fact_breaks_the_chain() {
    let ev = DynamicEvent::new("x/1", &Context::without_key())
        .redact("note")
        .build("2026-12-17T00:00:00Z")
        .unwrap();
    let mut t = MemTrail::default();
    t.emit(ev).unwrap();
    t.records[0].body["fields"]["note"] = json!({"d": "kept", "v": "x"});
    assert!(verify(&t.records).is_err());
}

#[test]
fn bad_input_is_an_error_not_a_silent_event() {
    let cx = Context::without_key();
    let t = "2026-12-17T00:00:00Z";
    assert!(matches!(
        DynamicEvent::new("", &cx).build(t),
        Err(Error::Canonical(_))
    ));
    assert!(DynamicEvent::new("x/1", &cx).redact("").build(t).is_err());
    let dup = DynamicEvent::new("x/1", &cx).keep("a", &1).keep("a", &2);
    assert!(dup.build(t).is_err());
    // control: the same calls without the fault build
    assert!(
        DynamicEvent::new("x/1", &cx)
            .keep("a", &1)
            .keep("b", &2)
            .build(t)
            .is_ok()
    );
}

#[test]
fn the_body_matches_a_typed_events_shape_and_the_store_accepts_it() {
    let dir = tempfile::tempdir().unwrap();
    let tr = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    let ev = DynamicEvent::new("x/1", &Context::without_key())
        .keep("n", &5)
        .build("2026-12-17T00:00:00Z")
        .unwrap();
    tr.emit(ev).unwrap();
    tr.verify_all().unwrap();
    // a kept integer beyond 2^53 - 1 is refused at emit, as for any body
    let big = DynamicEvent::new("x/1", &Context::without_key())
        .keep("n", &(1u64 << 60))
        .build("2026-12-17T00:00:01Z")
        .unwrap();
    assert!(matches!(tr.emit(big), Err(Error::UnsafeInteger { .. })));
}
