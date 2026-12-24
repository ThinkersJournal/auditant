// SPDX-License-Identifier: MIT OR Apache-2.0
//! A refused fencing token is reported as its own error, with the presented token and the stored
//! epoch, apart from a lost race (`Conflict`); and a fenced writer can sign checkpoints.
use auditant::*;
use serde_json::json;

fn ev(n: u64) -> Event {
    Event {
        time: "2026-12-21T00:00:00Z".into(),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"n": n}),
    }
}

fn open(dir: &tempfile::TempDir) -> SqliteTrail {
    SqliteTrail::open(&dir.path().join("t.db")).unwrap()
}

#[test]
fn a_token_below_the_epoch_is_a_stale_token_error_with_both_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    t.emit_fenced(ev(0), 5).unwrap();
    let e = t.emit_fenced(ev(1), 3).unwrap_err();
    assert_eq!(
        e,
        Error::StaleToken {
            seq: 1,
            token: 3,
            epoch: 5
        }
    );
    assert_eq!(t.head().unwrap().unwrap().seq, 0, "nothing was written");
    assert!(e.to_string().contains("token 3") && e.to_string().contains("epoch 5"));
}

#[test]
fn an_unfenced_append_on_a_fenced_trail_is_a_stale_token_error_with_token_zero() {
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    t.emit_fenced(ev(0), 5).unwrap();
    assert_eq!(
        t.emit(ev(1)).unwrap_err(),
        Error::StaleToken {
            seq: 1,
            token: 0,
            epoch: 5
        }
    );
}

#[test]
fn a_lost_race_with_a_current_token_is_still_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (open(&dir), open(&dir));
    let r0 = a.emit_fenced(ev(0), 5).unwrap();
    let head = Head {
        seq: r0.seq,
        hash: r0.hash,
        epoch: 5,
    };
    a.emit_after_fenced(Some(head.clone()), ev(1), 5).unwrap();
    let e = b.emit_after_fenced(Some(head), ev(2), 5).unwrap_err();
    assert!(matches!(e, Error::Conflict { seq: 1 }), "{e:?}");
}

#[test]
fn a_fenced_writer_signs_a_checkpoint_at_the_interval_and_a_stale_one_signs_none() {
    use ed25519_dalek::SigningKey;
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let time = "2026-12-21T00:00:10Z";
    let (r0, cp0) = t.emit_checkpointed_fenced(ev(0), 2, time, &key, 4).unwrap();
    assert_eq!((r0.seq, cp0.is_none()), (0, true));
    let (r1, cp1) = t.emit_checkpointed_fenced(ev(1), 2, time, &key, 4).unwrap();
    let cp1 = cp1.expect("a checkpoint at seq 1");
    assert_eq!(r1.seq, 1);
    assert_eq!(cp1.seq, 1);
    // a stale token appends nothing and signs nothing
    let e = t
        .emit_checkpointed_fenced(ev(2), 2, time, &key, 3)
        .unwrap_err();
    assert_eq!(
        e,
        Error::StaleToken {
            seq: 2,
            token: 3,
            epoch: 4
        }
    );
    assert_eq!(t.head().unwrap().unwrap().seq, 1);
    // an interval of 0 is refused, as for emit_checkpointed
    assert!(matches!(
        t.emit_checkpointed_fenced(ev(2), 0, time, &key, 4),
        Err(Error::Store(_))
    ));
}

#[test]
fn the_stored_epoch_is_checked_whatever_epoch_the_head_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let t = SqliteTrail::open(&path).unwrap();
    t.emit(ev(0)).unwrap();
    t.emit_fenced(ev(1), 5).unwrap();
    let cur = t.head().unwrap().unwrap();
    let low = Head {
        epoch: 0,
        ..cur.clone()
    };
    assert_eq!(
        t.emit_after(Some(low), ev(99)).unwrap_err(),
        Error::StaleToken {
            seq: 2,
            token: 0,
            epoch: 5
        }
    );
    drop(t);
    // Nothing was stored: the head is where it was and the trail verifies.
    let t = SqliteTrail::open(&path).unwrap();
    let head = t.head().unwrap().unwrap();
    assert_eq!(head.seq, 1);
    assert_eq!(t.verify_all().unwrap(), Some(head.hash));
    // The sequence number is still free for the current holder.
    assert_eq!(t.emit_after_fenced(Some(cur), ev(2), 5).unwrap().seq, 2);
}

#[test]
fn a_repeat_is_checked_against_the_stored_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    let r0 = t.emit_fenced(ev(0), 2).unwrap();
    let head = Head {
        seq: r0.seq,
        hash: r0.hash,
        epoch: 2,
    };
    let r1 = t.emit_after_fenced(Some(head.clone()), ev(1), 2).unwrap();
    // The same event after the same head and token: the stored record comes back.
    assert_eq!(
        t.emit_after_fenced(Some(head.clone()), ev(1), 2).unwrap(),
        r1
    );
    // A newer holder writes; the same repeat is now refused, whichever epoch the head names.
    t.emit_fenced(ev(2), 3).unwrap();
    let refused = Error::StaleToken {
        seq: 1,
        token: 2,
        epoch: 3,
    };
    assert_eq!(
        t.emit_after_fenced(Some(head.clone()), ev(1), 2)
            .unwrap_err(),
        refused
    );
    let newer = Head { epoch: 3, ..head };
    assert_eq!(
        t.emit_after_fenced(Some(newer), ev(1), 2).unwrap_err(),
        refused
    );
}

#[test]
fn an_unfenced_checkpointed_append_on_a_fenced_trail_is_a_stale_token_error() {
    use ed25519_dalek::SigningKey;
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    let key = SigningKey::from_bytes(&[7u8; 32]);
    t.emit_fenced(ev(0), 5).unwrap();
    assert_eq!(
        t.emit_checkpointed(ev(1), 2, "2026-12-21T00:00:10Z", &key)
            .unwrap_err(),
        Error::StaleToken {
            seq: 1,
            token: 0,
            epoch: 5
        }
    );
    assert_eq!(t.head().unwrap().unwrap().seq, 0, "nothing was written");
}

#[test]
fn verify_all_on_an_empty_sqlite_trail_is_none_and_on_a_written_one_the_head_hash() {
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    assert_eq!(t.verify_all().unwrap(), None);
    let r = t.emit(ev(0)).unwrap();
    assert_eq!(t.verify_all().unwrap(), Some(r.hash));
}

#[test]
fn a_checkpoint_from_a_fenced_append_verifies_with_its_key_and_is_refused_with_another() {
    use ed25519_dalek::SigningKey;
    let dir = tempfile::tempdir().unwrap();
    let t = open(&dir);
    let key = SigningKey::from_bytes(&[3u8; 32]);
    let other = SigningKey::from_bytes(&[4u8; 32]);
    let time = "2026-12-21T00:00:10Z";
    let mut got = Vec::new();
    for n in 0..5 {
        let (_, cp) = t.emit_checkpointed_fenced(ev(n), 2, time, &key, 7).unwrap();
        got.extend(cp);
    }
    assert_eq!(got.iter().map(|c| c.seq).collect::<Vec<_>>(), vec![1, 3]);
    let head = t.head().unwrap().unwrap();
    assert_eq!(
        t.verify_against(&got[0], &key.verifying_key()).unwrap(),
        Some(head.hash)
    );
    assert_eq!(
        t.verify_against(&got[0], &other.verifying_key()),
        Err(Error::BadSignature)
    );
    let json = serde_json::to_string(&got[0]).unwrap();
    assert_eq!(serde_json::from_str::<Checkpoint>(&json).unwrap(), got[0]);
}
