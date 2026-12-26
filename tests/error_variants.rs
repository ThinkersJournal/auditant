// SPDX-License-Identifier: MIT OR Apache-2.0
//! Each of these errors is asserted by name, with the values it carries.
use auditant::*;
use serde_json::json;

fn trail(n: u64) -> MemTrail {
    let mut t = MemTrail::default();
    for i in 0..n {
        t.emit(Event {
            time: format!("2026-12-21T00:00:{i:02}Z"),
            schema: "t/1".into(),
            key_id: None,
            body: json!({"n": i}),
        })
        .unwrap();
    }
    t
}

#[test]
fn a_missing_record_is_a_bad_seq_naming_the_record_found_and_the_one_expected() {
    let mut t = trail(4);
    t.records.remove(1);
    assert_eq!(
        verify(&t.records),
        Err(Error::BadSeq {
            seq: 2,
            expected: 1
        })
    );
    // control: the untouched trail verifies
    assert!(verify(&trail(4).records).is_ok());
}

#[test]
fn a_segment_that_does_not_start_where_it_says_is_a_bad_seq() {
    let t = trail(4);
    assert_eq!(
        verify_segment(&t.records[1..], 0, GENESIS),
        Err(Error::BadSeq {
            seq: 1,
            expected: 0
        })
    );
}

#[test]
fn an_empty_export_and_an_empty_segment_are_corrupt() {
    assert!(
        matches!(Segment::from_jsonl(""), Err(Error::Corrupt(m)) if m.contains("empty export"))
    );
    assert!(matches!(Segment::new(vec![]), Err(Error::Corrupt(m)) if m.contains("at least one")));
    // control: a real segment round-trips
    let seg = Segment::new(trail(2).records).unwrap();
    assert!(Segment::from_jsonl(&seg.to_jsonl().unwrap()).is_ok());
}

#[test]
fn a_checkpoint_interval_of_zero_is_a_store_error() {
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    let key = ed25519_dalek::SigningKey::from_bytes(&[1u8; 32]);
    let e = t
        .emit_checkpointed(
            Event {
                time: "2026-12-21T00:00:00Z".into(),
                schema: "t/1".into(),
                key_id: None,
                body: json!({}),
            },
            0,
            "2026-12-21T00:00:01Z",
            &key,
        )
        .unwrap_err();
    assert!(
        matches!(&e, Error::Store(m) if m.contains("at least 1")),
        "{e:?}"
    );
}

#[test]
fn a_pruned_trail_is_refused_by_verify_all_naming_the_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    for i in 0..4 {
        t.emit(Event {
            time: format!("2026-12-26T00:00:{i:02}Z"),
            schema: "t/1".into(),
            key_id: None,
            body: json!({"n": i}),
        })
        .unwrap();
    }
    // control: before pruning, verify_all succeeds
    assert!(t.verify_all().unwrap().is_some());
    let key = ed25519_dalek::SigningKey::from_bytes(&[1u8; 32]);
    let r = t.export_segment(1, 1).unwrap().records.remove(0);
    let cp = Checkpoint::sign(&r, "2026-12-26T01:00:00Z", &key).unwrap();
    t.prune(&cp, &key.verifying_key()).unwrap();
    assert_eq!(t.verify_all(), Err(Error::Pruned { anchor_seq: 1 }));
    assert_eq!(
        Error::Pruned { anchor_seq: 1 }.to_string(),
        "the trail is pruned up to the anchor at seq 1"
    );
}
