// SPDX-License-Identifier: MIT OR Apache-2.0
// Runs on every OS (persistant 0.18.30 fixed the fresh-lockfile SQLite key). Verified on Windows 2026-11-19, fresh lockfile, libsqlite3-sys 0.40.0 (5 pass).
use auditant::*;
use serde_json::json;

fn ev(n: u64) -> Event {
    Event {
        time: format!("2026-11-19T00:00:{n:02}Z"),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"action":"a","actor":"u","outcome":"ok","n":n}),
    }
}

#[test]
fn emit_verify_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trail.db");
    {
        let t = SqliteTrail::open(&path).unwrap();
        for i in 0..4 {
            t.emit(ev(i)).unwrap();
        }
        assert_eq!(t.head().unwrap().unwrap().seq, 3);
        assert!(t.verify_all().unwrap().is_some());
    }
    let t = SqliteTrail::open(&path).unwrap();
    t.emit(ev(4)).unwrap();
    assert_eq!(t.head().unwrap().unwrap().seq, 4);
    t.verify_all().unwrap();
}

#[test]
fn two_writers_from_the_same_head_exactly_one_wins() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trail.db");
    let a = SqliteTrail::open(&path).unwrap();
    a.emit(ev(0)).unwrap();
    let head = a.head().unwrap();
    let b = SqliteTrail::open(&path).unwrap();
    let ra = a.emit_after(head.clone(), ev(1));
    let rb = b.emit_after(head, ev(2));
    assert!(ra.is_ok());
    assert_eq!(rb, Err(Error::Conflict { seq: 1 }));
    assert_eq!(a.verify_all().unwrap(), b.verify_all().unwrap());
    assert_eq!(a.head().unwrap().unwrap().seq, 1);
}

#[test]
fn negative_control_a_plain_put_would_silently_overwrite() {
    // Shows the guard is what stops the loss: a raw `put` (no put_if_absent) replaces record 1,
    // and the trail then fails verification, so the two-writer test above is not vacuous.
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    t.emit(ev(0)).unwrap();
    let r1 = t.emit(ev(1)).unwrap();
    let mut forged = r1.clone();
    forged.body = json!({"action":"x","actor":"evil","outcome":"ok"});
    t.raw()
        .put(
            &format!("rec/{:020}", 1),
            serde_json::to_vec(&forged).unwrap(),
            None,
        )
        .unwrap();
    assert_eq!(t.verify_all(), Err(Error::HashMismatch { seq: 1 }));
}

#[test]
fn crash_orphan_is_adopted_on_open() {
    // Simulate a crash after the record write and before the head advance.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let t = SqliteTrail::open(&path).unwrap();
    let r0 = t.emit(ev(0)).unwrap();
    let orphan = next_record(Some(&r0), ev(1)).unwrap();
    assert!(
        t.raw()
            .put_if_absent(
                &format!("rec/{:020}", 1),
                serde_json::to_vec(&orphan).unwrap(),
                None
            )
            .unwrap()
    );
    assert_eq!(t.head().unwrap().unwrap().seq, 0); // head did not move
    drop(t);
    let t = SqliteTrail::open(&path).unwrap();
    assert_eq!(t.head().unwrap().unwrap().seq, 1); // adopted
    t.verify_all().unwrap();
    t.emit(ev(2)).unwrap();
    t.verify_all().unwrap();
}

#[test]
fn a_forged_orphan_is_refused_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let t = SqliteTrail::open(&path).unwrap();
    let r0 = t.emit(ev(0)).unwrap();
    let mut bad = next_record(Some(&r0), ev(1)).unwrap();
    bad.body = json!({"tampered": true}); // hash no longer matches
    t.raw()
        .put_if_absent(
            &format!("rec/{:020}", 1),
            serde_json::to_vec(&bad).unwrap(),
            None,
        )
        .unwrap();
    drop(t);
    assert!(SqliteTrail::open(&path).is_err());
}

#[test]
fn checkpoints_through_the_store_every_n_and_t3_t4() {
    let k = SigningKey::from_bytes(&[7; 32]);
    let vk = k.verifying_key();
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("c.db")).unwrap();
    let time = "2026-12-15T00:00:00Z";
    let mut made = vec![];
    for i in 0..7 {
        let (_, cp) = t.emit_checkpointed(ev(i), 3, time, &k).unwrap();
        if let Some(cp) = cp {
            made.push(cp.seq);
        }
    }
    assert_eq!(made, vec![2, 5]);
    assert!(t.checkpoint(1).unwrap().is_none());
    let latest = t.latest_checkpoint().unwrap().unwrap();
    assert_eq!(latest.seq, 5);
    assert_eq!(latest, t.checkpoint(5).unwrap().unwrap());
    assert!(t.verify_against(&latest, &vk).is_ok());
    // write-once: a second checkpoint at the same seq is refused and the first stays
    let other = Checkpoint::sign(
        &t.export_segment(5, 5).unwrap().records[0],
        "2026-12-15T01:00:00Z",
        &k,
    )
    .unwrap();
    assert!(!t.write_checkpoint(&other).unwrap());
    assert_eq!(t.checkpoint(5).unwrap().unwrap().time, time);
    // wrong key fails
    assert_eq!(
        t.verify_against(&latest, &SigningKey::from_bytes(&[8; 32]).verifying_key()),
        Err(Error::BadSignature)
    );
    // a checkpoint beyond the trail (T3, simulated by a checkpoint from a longer trail) fails
    let mut longer = MemTrail::default();
    for i in 0..9 {
        longer.emit(ev(i)).unwrap();
    }
    let far = Checkpoint::sign(&longer.records[8], time, &k).unwrap();
    assert!(matches!(
        t.verify_against(&far, &vk),
        Err(Error::Truncated { .. })
    ));
    // every = 0 refused
    assert!(t.emit_checkpointed(ev(9), 0, time, &k).is_err());
}
