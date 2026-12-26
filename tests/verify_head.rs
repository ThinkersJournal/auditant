// SPDX-License-Identifier: MIT OR Apache-2.0
//! `verify_all` compares what it reads with the stored head: records missing at either end, or a last record that is not the one
//! the head names, are an error.
use auditant::*;
use serde_json::json;

const INTACT_HEAD: &str = "9701868c26ff599415d78ebc7da6fa32cfcf1529eaa924338b58ded7753da49b";

fn ev(n: u64, tag: &str) -> Event {
    Event {
        time: format!("2026-12-26T00:00:{n:02}Z"),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"n": n, "tag": tag}),
    }
}

fn rec(seq: u64) -> String {
    format!("rec/{seq:020}")
}

fn trail_tagged(n: u64, tag: &str) -> (tempfile::TempDir, SqliteTrail) {
    let d = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&d.path().join("t.db")).unwrap();
    for i in 0..n {
        t.emit(ev(i, tag)).unwrap();
    }
    (d, t)
}

fn trail(n: u64) -> (tempfile::TempDir, SqliteTrail) {
    trail_tagged(n, "a")
}

fn put_record(t: &SqliteTrail, r: &Record) {
    t.raw().delete(&rec(r.seq)).unwrap();
    t.raw()
        .put_if_absent(&rec(r.seq), serde_json::to_vec(r).unwrap(), None)
        .unwrap();
}

#[test]
fn an_intact_trail_verifies_to_the_head_hash_it_always_gave() {
    let (_d, t) = trail(5);
    assert_eq!(t.verify_all().unwrap().as_deref(), Some(INTACT_HEAD));
}

#[test]
fn an_empty_trail_still_verifies_to_none() {
    let d = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&d.path().join("t.db")).unwrap();
    assert_eq!(t.verify_all(), Ok(None));
}

#[test]
fn the_first_record_deleted_is_reported() {
    let (_d, t) = trail(5);
    t.raw().delete(&rec(0)).unwrap();
    assert!(matches!(t.verify_all(), Err(Error::Corrupt(m)) if m.contains("record 0")));
}

#[test]
fn the_first_four_records_deleted_are_reported() {
    let (_d, t) = trail(5);
    for s in 0..4 {
        t.raw().delete(&rec(s)).unwrap();
    }
    assert!(matches!(t.verify_all(), Err(Error::Corrupt(m)) if m.contains("record 0")));
}

#[test]
fn all_five_records_deleted_are_reported() {
    let (_d, t) = trail(5);
    for s in 0..5 {
        t.raw().delete(&rec(s)).unwrap();
    }
    assert!(matches!(t.verify_all(), Err(Error::Corrupt(m)) if m.contains("record 0")));
}

#[test]
fn a_record_deleted_in_the_middle_is_reported() {
    let (_d, t) = trail(5);
    t.raw().delete(&rec(2)).unwrap();
    assert!(matches!(t.verify_all(), Err(Error::Corrupt(m)) if m.contains("record 2")));
}

#[test]
fn the_last_record_deleted_while_the_head_names_it_is_reported() {
    let (_d, t) = trail(5);
    t.raw().delete(&rec(4)).unwrap();
    assert!(matches!(t.verify_all(), Err(Error::Corrupt(m)) if m.contains("record 4")));
}

#[test]
fn a_last_record_replaced_by_a_valid_one_the_head_does_not_name_is_reported() {
    let (_d, t) = trail(5);
    // the same first four records, then a different fifth: it chains correctly from record 3
    let d2 = tempfile::tempdir().unwrap();
    let alt = SqliteTrail::open(&d2.path().join("t.db")).unwrap();
    for i in 0..4 {
        alt.emit(ev(i, "a")).unwrap();
    }
    alt.emit(ev(4, "different")).unwrap();
    let other = alt.export_segment(4, 4).unwrap().records.remove(0);
    let prev = t.export_segment(3, 3).unwrap().records.remove(0).hash;
    // control: the replacement is a valid record at seq 4 after record 3 of this trail
    assert!(verify_segment(std::slice::from_ref(&other), 4, &prev).is_ok());
    put_record(&t, &other);
    assert!(matches!(t.verify_all(), Err(Error::Corrupt(m)) if m.contains("head")));
}

#[test]
fn a_record_written_but_not_yet_in_the_head_is_not_an_error() {
    let (_d, t) = trail(5);
    let (_d2, longer) = trail(6);
    let orphan = longer.export_segment(5, 5).unwrap().records.remove(0);
    put_record(&t, &orphan);
    assert!(t.verify_all().unwrap().is_some());
}

#[test]
fn an_edited_record_is_still_a_hash_mismatch() {
    let (_d, t) = trail(5);
    let mut r = t.export_segment(1, 1).unwrap().records.remove(0);
    r.body = json!({"n": "edited"});
    put_record(&t, &r);
    assert_eq!(t.verify_all(), Err(Error::HashMismatch { seq: 1 }));
}
