// SPDX-License-Identifier: MIT OR Apache-2.0
//! The README's limit on numbers: two decimal spellings that read as the same double hash the
//! same, and two different doubles hash differently.
use auditant::*;

fn first_hash(body: &str) -> String {
    let mut t = MemTrail::default();
    t.emit(Event {
        time: "2026-12-24T00:00:00Z".into(),
        schema: "t/1".into(),
        key_id: None,
        body: serde_json::from_str(body).unwrap(),
    })
    .unwrap();
    t.records[0].hash.clone()
}

#[test]
fn two_spellings_of_the_same_double_hash_the_same() {
    assert_eq!(first_hash(r#"{"n":1.0}"#), first_hash(r#"{"n":1.00}"#));
    assert_eq!(first_hash(r#"{"n":0.1}"#), first_hash(r#"{"n":0.10}"#));
    assert_eq!(first_hash(r#"{"n":100.0}"#), first_hash(r#"{"n":1e2}"#));
}

#[test]
fn control_two_different_doubles_hash_differently() {
    assert_ne!(first_hash(r#"{"n":0.1}"#), first_hash(r#"{"n":0.2}"#));
    assert_ne!(first_hash(r#"{"n":1.0}"#), first_hash(r#"{"n":1.5}"#));
}
