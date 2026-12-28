// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pruning keeps verification whole: the trail below a signed checkpoint can be removed, and what
//! remains still verifies from that checkpoint. Each refusal below is asserted by name.
use auditant::*;
use serde_json::json;
use std::path::Path;

const GOLDEN_HEAD: &str = "9701868c26ff599415d78ebc7da6fa32cfcf1529eaa924338b58ded7753da49b";

fn key() -> (SigningKey, VerifyingKey) {
    let k = SigningKey::from_bytes(&[7u8; 32]);
    let v = k.verifying_key();
    (k, v)
}

fn other_key() -> (SigningKey, VerifyingKey) {
    let k = SigningKey::from_bytes(&[9u8; 32]);
    let v = k.verifying_key();
    (k, v)
}

fn ev(n: u64) -> Event {
    Event {
        time: format!("2026-12-26T00:00:{n:02}Z"),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"n": n}),
    }
}

fn trail_at(dir: &Path, n: u64) -> SqliteTrail {
    let t = SqliteTrail::open(&dir.join("t.db")).unwrap();
    for i in 0..n {
        t.emit(ev(i)).unwrap();
    }
    t
}

fn rec_key(seq: u64) -> String {
    format!("rec/{seq:020}")
}

fn present(t: &SqliteTrail, seq: u64) -> bool {
    t.raw().get(&rec_key(seq)).unwrap().is_some()
}

fn cp_at(t: &SqliteTrail, seq: u64, signer: &SigningKey) -> Checkpoint {
    let r = t.export_segment(seq, seq).unwrap().records.remove(0);
    Checkpoint::sign(&r, "2026-12-26T01:00:00Z", signer).unwrap()
}

#[test]
fn verify_all_on_an_unpruned_trail_gives_the_value_it_gave_before_pruning_existed() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 5);
    assert_eq!(t.verify_all().unwrap().as_deref(), Some(GOLDEN_HEAD));
}

#[test]
fn verify_anchored_on_an_unpruned_trail_equals_verify_all() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 5);
    assert_eq!(t.verify_anchored(&key().1), t.verify_all());
    assert_eq!(t.anchor().unwrap(), None);
}

#[test]
fn a_pruned_trail_verifies_from_its_anchor_to_the_same_head_hash() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let before = t.verify_all().unwrap();
    let cp = cp_at(&t, 5, &key().0);
    assert_eq!(t.prune(&cp, &key().1).unwrap(), 6);
    assert_eq!(t.verify_anchored(&key().1).unwrap(), before);
    assert_eq!(t.anchor().unwrap(), Some(cp));
    for seq in 0..=5 {
        assert!(!present(&t, seq), "record {seq} is removed");
    }
    for seq in 6..10 {
        assert!(present(&t, seq), "record {seq} stays");
    }
    assert_eq!(t.head().unwrap().unwrap().seq, 9);
}

#[test]
fn a_pruned_trail_still_verifies_after_reopening_and_takes_more_appends() {
    let d = tempfile::tempdir().unwrap();
    {
        let t = trail_at(d.path(), 10);
        t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    }
    let t = SqliteTrail::open(&d.path().join("t.db")).unwrap();
    assert!(t.verify_anchored(&key().1).unwrap().is_some());
    assert_eq!(t.emit(ev(10)).unwrap().seq, 10);
    let head = t.verify_anchored(&key().1).unwrap();
    assert_eq!(head, Some(t.export_segment(10, 10).unwrap().header.head));
}

#[test]
fn verify_all_on_a_pruned_trail_says_it_is_pruned_and_never_reports_an_empty_trail() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    assert_eq!(t.verify_all(), Err(Error::Pruned { anchor_seq: 5 }));
}

#[test]
fn a_checkpoint_for_a_different_record_is_refused_and_nothing_is_removed() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    // The hash of record 4 under the seq of record 5, signed correctly.
    let r4 = t.export_segment(4, 4).unwrap().records.remove(0);
    let wrong = {
        let mut r = r4;
        r.seq = 5;
        Checkpoint::sign(&r, "2026-12-26T01:00:00Z", &key().0).unwrap()
    };
    assert_eq!(
        t.prune(&wrong, &key().1),
        Err(Error::CheckpointMismatch { seq: 5 })
    );
    assert!(present(&t, 0), "nothing removed");
    assert_eq!(t.anchor().unwrap(), None);
}

#[test]
fn a_checkpoint_signed_by_another_key_is_refused_and_nothing_is_removed() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let cp = cp_at(&t, 5, &other_key().0);
    assert_eq!(t.prune(&cp, &key().1), Err(Error::BadSignature));
    assert!(present(&t, 0));
    assert_eq!(t.anchor().unwrap(), None);
}

#[test]
fn a_checkpoint_at_or_past_the_head_is_refused_and_nothing_is_removed() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let at_head = cp_at(&t, 9, &key().0);
    assert!(matches!(
        t.prune(&at_head, &key().1),
        Err(Error::Truncated { .. })
    ));
    // past the head: a validly signed checkpoint for a record this trail does not have
    let d2 = tempfile::tempdir().unwrap();
    let longer = trail_at(d2.path(), 13);
    let past_head = cp_at(&longer, 12, &key().0);
    assert!(matches!(
        t.prune(&past_head, &key().1),
        Err(Error::Truncated {
            checkpoint_seq: 12,
            trail_len: 9
        })
    ));
    assert!(present(&t, 0));
    assert_eq!(t.anchor().unwrap(), None);
}

#[test]
fn a_prune_that_does_not_go_past_the_anchor_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let older = cp_at(&t, 3, &key().0);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    // An older genuine checkpoint cannot be taken for the anchor, and the same one is not a prune.
    assert_eq!(
        t.prune(&older, &key().1),
        Err(Error::Pruned { anchor_seq: 5 })
    );
    assert_eq!(
        t.prune(&t.anchor().unwrap().unwrap(), &key().1),
        Err(Error::Pruned { anchor_seq: 5 })
    );
}

#[test]
fn a_later_prune_goes_further_and_the_trail_still_verifies() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let before = t.verify_all().unwrap();
    t.prune(&cp_at(&t, 3, &key().0), &key().1).unwrap();
    assert_eq!(t.prune(&cp_at(&t, 7, &key().0), &key().1).unwrap(), 4);
    assert_eq!(t.verify_anchored(&key().1).unwrap(), before);
    assert_eq!(t.anchor().unwrap().unwrap().seq, 7);
}

#[test]
fn a_missing_anchor_fails_verification() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    t.raw().delete("anchor").unwrap();
    assert!(matches!(
        t.verify_anchored(&key().1),
        Err(Error::Corrupt(_))
    ));
    // control: the same trail with the anchor stored verifies
    let d2 = tempfile::tempdir().unwrap();
    let ok = trail_at(d2.path(), 10);
    ok.prune(&cp_at(&ok, 5, &key().0), &key().1).unwrap();
    assert!(ok.verify_anchored(&key().1).is_ok());
}

#[test]
fn records_missing_before_the_head_with_no_anchor_fail_verification() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 6);
    for seq in 0..=2 {
        t.raw().delete(&rec_key(seq)).unwrap();
    }
    assert!(matches!(
        t.verify_anchored(&key().1),
        Err(Error::Corrupt(_))
    ));
}

fn replace_anchor(t: &SqliteTrail, cp: &Checkpoint) {
    t.raw().delete("anchor").unwrap();
    assert!(
        t.raw()
            .put_if_absent("anchor", serde_json::to_vec(cp).unwrap(), None)
            .unwrap()
    );
}

#[test]
fn an_anchor_with_an_edited_hash_fails_its_signature() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    let mut a = t.anchor().unwrap().unwrap();
    a.hash = "11".repeat(32);
    replace_anchor(&t, &a);
    assert_eq!(t.verify_anchored(&key().1), Err(Error::BadSignature));
}

#[test]
fn an_anchor_signed_by_another_key_fails_its_signature() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    // The attacker re-signs the right seq and hash with a key of their own.
    replace_anchor(&t, &{
        let mut a = t.anchor().unwrap().unwrap();
        let r = Record {
            seq: a.seq,
            hash: a.hash.clone(),
            ..t.export_segment(6, 6).unwrap().records.remove(0)
        };
        a = Checkpoint::sign(&r, "2026-12-26T01:00:00Z", &other_key().0).unwrap();
        a
    });
    assert_eq!(t.verify_anchored(&key().1), Err(Error::BadSignature));
}

#[test]
fn an_older_valid_anchor_put_back_fails_because_the_records_below_it_are_gone() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let older = cp_at(&t, 3, &key().0); // signed, genuine
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    replace_anchor(&t, &older);
    assert!(
        matches!(t.verify_anchored(&key().1), Err(Error::Corrupt(m)) if m.contains("record 4")),
        "the records between the older anchor and the first remaining one are gone"
    );
}

#[test]
fn an_edited_first_remaining_record_is_found() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    let mut r6 = t.export_segment(6, 6).unwrap().records.remove(0);
    r6.body = json!({"n": "edited"});
    t.raw().delete(&rec_key(6)).unwrap();
    t.raw()
        .put_if_absent(&rec_key(6), serde_json::to_vec(&r6).unwrap(), None)
        .unwrap();
    assert_eq!(
        t.verify_anchored(&key().1),
        Err(Error::HashMismatch { seq: 6 })
    );
}

#[test]
fn a_record_removed_from_the_end_of_a_pruned_trail_is_found() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    t.raw().delete(&rec_key(9)).unwrap();
    assert!(matches!(
        t.verify_anchored(&key().1),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn prune_checks_the_chain_below_the_checkpoint_and_removes_nothing_if_it_is_damaged() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    let cp = cp_at(&t, 5, &key().0);
    let mut r2 = t.export_segment(2, 2).unwrap().records.remove(0);
    r2.body = json!({"n": "edited"});
    t.raw().delete(&rec_key(2)).unwrap();
    t.raw()
        .put_if_absent(&rec_key(2), serde_json::to_vec(&r2).unwrap(), None)
        .unwrap();
    assert_eq!(t.prune(&cp, &key().1), Err(Error::HashMismatch { seq: 2 }));
    assert!(present(&t, 0));
    assert_eq!(t.anchor().unwrap(), None);
}

#[test]
fn a_pruned_trail_whose_last_record_is_not_the_one_the_head_names_is_found() {
    let d = tempfile::tempdir().unwrap();
    let t = trail_at(d.path(), 10);
    t.prune(&cp_at(&t, 5, &key().0), &key().1).unwrap();
    // a valid record 9 for the same first nine records but another event: it chains, the head does not name it
    let d2 = tempfile::tempdir().unwrap();
    let alt = SqliteTrail::open(&d2.path().join("t.db")).unwrap();
    for i in 0..9 {
        alt.emit(ev(i)).unwrap();
    }
    let mut other = ev(9);
    other.body = json!({"n": "different"});
    alt.emit(other).unwrap();
    let r9 = alt.export_segment(9, 9).unwrap().records.remove(0);
    // control: the same bytes the store holds for record 9 are what the head names
    assert_ne!(r9.hash, t.head().unwrap().unwrap().hash);
    t.raw().delete(&rec_key(9)).unwrap();
    t.raw()
        .put_if_absent(&rec_key(9), serde_json::to_vec(&r9).unwrap(), None)
        .unwrap();
    assert!(matches!(
        t.verify_anchored(&key().1),
        Err(Error::Corrupt(m)) if m.contains("head")
    ));
}
