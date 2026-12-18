// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests added for the mutants `cargo mutants` reported missed (docs/MUTATION-RECORD.md, ROADMAP row 21).
use auditant::*;
use persistant::registry::Endpoint;
use redactant::{Context, FingerprintKey, Redact};
use serde_json::json;

const MAX_SEQ: u64 = (1 << 53) - 1;

fn ev(n: u64) -> Event {
    Event {
        time: format!("2026-12-17T00:00:{n:02}Z"),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"action":"a","actor":"u","outcome":"ok","n":n}),
    }
}

fn trail(n: u64) -> MemTrail {
    let mut t = MemTrail::default();
    for i in 0..n {
        t.emit(ev(i)).unwrap();
    }
    t
}

#[test]
fn error_display_says_which_record_and_what() {
    let s = Error::HashMismatch { seq: 4 }.to_string();
    assert!(s.contains("record 4") && s.contains("hash"), "{s}");
}

#[test]
fn sqlite_trail_debug_names_the_type() {
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    assert!(format!("{t:?}").contains("SqliteTrail"));
}

#[test]
fn verify_segment_accepts_seq_at_the_limit_and_refuses_one_beyond() {
    let before = Record {
        seq: MAX_SEQ - 1,
        time: "2026-12-17T00:00:00Z".into(),
        schema: "t/1".into(),
        key_id: None,
        prev: GENESIS.into(),
        alg: ALG_BLAKE3_V1.into(),
        body: json!({}),
        hash: "h".into(),
    };
    let at_limit = next_record(Some(&before), ev(1)).unwrap();
    assert_eq!(at_limit.seq, MAX_SEQ);
    assert!(verify_segment(std::slice::from_ref(&at_limit), MAX_SEQ, "h").is_ok());
    let mut beyond = at_limit.clone();
    beyond.seq = MAX_SEQ + 1;
    assert_eq!(
        verify_segment(&[beyond], MAX_SEQ + 1, "h"),
        Err(Error::SeqTooLarge { seq: MAX_SEQ + 1 })
    );
}

#[test]
fn segment_follows_needs_both_the_seq_and_the_link() {
    let t = trail(6);
    let segs = segments(&t.records, 3).unwrap();
    let (a, b) = (&segs[0], &segs[1]);
    assert!(b.follows(a));
    let mut wrong_link = b.clone();
    wrong_link.header.prev = "not-the-head".into();
    assert!(!wrong_link.follows(a), "right seq, wrong link");
    let mut wrong_seq = b.clone();
    wrong_seq.header.first_seq += 1;
    assert!(!wrong_seq.follows(a), "right link, wrong seq");
}

#[test]
fn segment_starts_trail_needs_both_seq_zero_and_genesis_prev() {
    let t = trail(3);
    let seg = segments(&t.records, 3).unwrap().remove(0);
    assert!(seg.starts_trail());
    let mut wrong_prev = seg.clone();
    wrong_prev.header.prev = "x".into();
    assert!(!wrong_prev.starts_trail(), "seq 0, wrong prev");
    let mut wrong_seq = seg.clone();
    wrong_seq.header.first_seq = 1;
    assert!(!wrong_seq.starts_trail(), "genesis prev, seq 1");
}

#[test]
fn a_malformed_checkpoint_signature_is_refused_not_a_panic() {
    let key = SigningKey::from_bytes(&[7; 32]);
    let t = trail(1);
    let good = Checkpoint::sign(&t.records[0], "2026-12-17T01:00:00Z", &key).unwrap();
    let vk = key.verifying_key();
    assert!(good.check_signature(&vk).is_ok());
    for bad in ["abc", "é0", "zz", ""] {
        let mut cp = good.clone();
        cp.sig = bad.into();
        assert_eq!(cp.check_signature(&vk), Err(Error::BadSignature), "{bad:?}");
    }
    // odd length with ascii only, and even length with a multi-byte char
    let mut odd = good.clone();
    odd.sig.push('0');
    assert_eq!(odd.check_signature(&vk), Err(Error::BadSignature));
}

#[test]
fn namespaces_in_one_database_keep_separate_heads() {
    let dir = tempfile::tempdir().unwrap();
    let ep = Endpoint::path(&dir.path().join("t.db"));
    let a = SqliteTrail::open_backend("sqlite", &ep, "a").unwrap();
    let b = SqliteTrail::open_backend("sqlite", &ep, "b").unwrap();
    a.emit(ev(0)).unwrap();
    assert!(a.head().unwrap().is_some());
    assert!(b.head().unwrap().is_none(), "b saw a's head");
    b.emit(ev(0)).unwrap();
    b.emit(ev(1)).unwrap();
    assert_eq!(a.head().unwrap().unwrap().seq, 0);
    assert_eq!(b.head().unwrap().unwrap().seq, 1);
}

#[test]
fn an_orphan_with_a_valid_hash_but_the_wrong_link_is_refused_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let t = SqliteTrail::open(&path).unwrap();
    t.emit(ev(0)).unwrap();
    // A record that is internally valid and has the right seq (1) but chains to some other record 0.
    let other0 = next_record(None, ev(9)).unwrap();
    let orphan = next_record(Some(&other0), ev(1)).unwrap();
    assert_eq!(orphan.seq, 1);
    t.raw()
        .put_if_absent(
            &format!("rec/{:020}", 1),
            serde_json::to_vec(&orphan).unwrap(),
            None,
        )
        .unwrap();
    drop(t);
    assert!(SqliteTrail::open(&path).is_err());
}

#[derive(Redact)]
struct Who {
    #[redact(fingerprint)]
    email: String,
}

#[test]
fn a_fingerprint_field_with_a_key_is_stored_as_a_fingerprint() {
    let key = FingerprintKey::new(&[7u8; 32]).unwrap();
    let w = Who {
        email: "a@example.invalid".into(),
    };
    let e = typed_event("2026-12-17T00:00:00Z", &w, &Context::with_key(&key)).unwrap();
    assert_eq!(e.body["fields"]["email"]["d"], "fp");
    let v = e.body["fields"]["email"]["v"].as_str().unwrap();
    assert!(!v.is_empty() && !v.contains("example"));
}
