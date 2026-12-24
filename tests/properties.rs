// SPDX-License-Identifier: MIT OR Apache-2.0
//! Property tests over the chain verifier (ROADMAP row 22): for generated trails, a clean trail
//! verifies, any single edit is caught at the edited record, deleting or swapping records inside
//! the trail is caught, and a slice verifies as a segment from its predecessor's hash. The one
//! thing that is NOT caught is dropping the tail, which `verify` documents as out of scope without
//! an external checkpoint; a property below pins that so it cannot change silently.
use auditant::*;
use proptest::prelude::*;
use serde_json::json;

const SAFE: i64 = (1 << 53) - 1;

fn event() -> impl Strategy<Value = Event> {
    (
        0u32..60,
        "[a-z]{1,8}/[0-9]",
        proptest::option::of("[a-z0-9]{1,6}"),
        "\\PC{0,12}",
        -SAFE..=SAFE,
    )
        .prop_map(|(sec, schema, key_id, action, n)| Event {
            time: format!("2026-12-18T00:00:{sec:02}Z"),
            schema,
            key_id,
            body: json!({"action": action, "n": n}),
        })
}

fn trail(evs: Vec<Event>) -> MemTrail {
    let mut t = MemTrail::default();
    for e in evs {
        t.emit(e).unwrap();
    }
    t
}

proptest! {
    #[test]
    fn a_generated_trail_verifies_and_returns_its_head(evs in proptest::collection::vec(event(), 0..16)) {
        let t = trail(evs);
        let head = verify(&t.records).unwrap();
        prop_assert_eq!(head, t.records.last().map(|r| r.hash.clone()));
    }

    #[test]
    fn any_single_edit_is_caught_at_the_edited_record(
        evs in proptest::collection::vec(event(), 1..12),
        pick in any::<prop::sample::Index>(),
        which in 0usize..4,
    ) {
        let mut t = trail(evs);
        let i = pick.index(t.records.len());
        match which {
            0 => t.records[i].body["extra"] = json!(true), // a field the event never had
            1 => t.records[i].schema.push('x'),
            2 => t.records[i].time = "2026-12-18T23:59:59Z".into(),
            _ => t.records[i].key_id = Some(format!("{}z", t.records[i].key_id.clone().unwrap_or_default())),
        }
        prop_assert_eq!(verify(&t.records), Err(Error::HashMismatch { seq: i as u64 }));
    }

    #[test]
    fn deleting_a_record_inside_the_trail_is_caught(
        evs in proptest::collection::vec(event(), 3..12),
        pick in any::<prop::sample::Index>(),
    ) {
        let mut t = trail(evs);
        // not the last record: dropping the tail is the documented gap, tested below
        let i = pick.index(t.records.len() - 1);
        t.records.remove(i);
        prop_assert!(verify(&t.records).is_err());
    }

    #[test]
    fn swapping_two_records_is_caught(
        evs in proptest::collection::vec(event(), 2..12),
        a in any::<prop::sample::Index>(),
        b in any::<prop::sample::Index>(),
    ) {
        let mut t = trail(evs);
        let (i, j) = (a.index(t.records.len()), b.index(t.records.len()));
        prop_assume!(i != j);
        t.records.swap(i, j);
        prop_assert!(verify(&t.records).is_err());
    }

    #[test]
    fn dropping_the_tail_is_not_detected_without_a_checkpoint(
        evs in proptest::collection::vec(event(), 2..12),
        keep in any::<prop::sample::Index>(),
    ) {
        let mut t = trail(evs);
        let n = keep.index(t.records.len() - 1) + 1; // keep 1..len-1 records
        t.records.truncate(n);
        prop_assert!(verify(&t.records).is_ok());
    }

    #[test]
    fn a_slice_verifies_as_a_segment_from_its_predecessor(
        evs in proptest::collection::vec(event(), 2..12),
        a in any::<prop::sample::Index>(),
        b in any::<prop::sample::Index>(),
    ) {
        let t = trail(evs);
        let (x, y) = (a.index(t.records.len()), b.index(t.records.len()));
        let (lo, hi) = (x.min(y), x.max(y));
        let prev = if lo == 0 { GENESIS.to_string() } else { t.records[lo - 1].hash.clone() };
        let head = verify_segment(&t.records[lo..=hi], lo as u64, &prev).unwrap();
        prop_assert_eq!(head, Some(t.records[hi].hash.clone()));
        // the wrong predecessor is refused
        prop_assert!(verify_segment(&t.records[lo..=hi], lo as u64, "not-a-hash").is_err());
    }
}

// ---- segments as JSON lines, and the fenced append path (ROADMAP row 22) ----

fn export_of(evs: Vec<Event>) -> (Segment, String) {
    let seg = Segment::new(trail(evs).records).unwrap();
    let text = seg.to_jsonl().unwrap();
    (seg, text)
}

proptest! {
    /// An export reads back as the same segment.
    #[test]
    fn a_segment_survives_jsonl(evs in proptest::collection::vec(event(), 1..10)) {
        let (seg, text) = export_of(evs);
        prop_assert_eq!(Segment::from_jsonl(&text).unwrap(), seg);
    }

    /// Whatever the text, reading it never panics.
    #[test]
    fn from_jsonl_never_panics(text in "\\PC{0,300}") {
        let _ = Segment::from_jsonl(&text);
    }

    /// Changing one character of a valid export either is refused or leaves the same segment
    /// (a change that does not alter the JSON); it never yields a different accepted segment.
    #[test]
    fn one_changed_character_never_gives_a_different_segment(
        evs in proptest::collection::vec(event(), 1..8),
        at in any::<proptest::sample::Index>(),
        with in proptest::char::range('!', '~'),
    ) {
        let (seg, text) = export_of(evs);
        let chars: Vec<char> = text.chars().collect();
        let i = at.index(chars.len());
        prop_assume!(chars[i] != with);
        let mut edited = chars.clone();
        edited[i] = with;
        let edited: String = edited.into_iter().collect();
        if let Ok(read) = Segment::from_jsonl(&edited) {
            prop_assert_eq!(read, seg);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Fenced appends follow a model: a token at or above the stored epoch is accepted and becomes
    /// the epoch, a lower one is a `Conflict` that writes nothing, and the trail always verifies.
    #[test]
    fn fenced_appends_follow_the_epoch_model(
        ops in proptest::collection::vec((0u64..6, event()), 0..14)
    ) {
        let dir = tempfile::tempdir().unwrap();
        let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
        let (mut epoch, mut count) = (0u64, 0u64);
        for (token, ev) in ops {
            let next = count;
            match t.emit_fenced(ev, token) {
                Ok(r) => {
                    prop_assert!(token >= epoch);
                    prop_assert_eq!(r.seq, next);
                    epoch = token;
                    count += 1;
                }
                Err(Error::StaleToken { seq, token: t, epoch: e }) => {
                    prop_assert!(token < epoch);
                    prop_assert_eq!((seq, t, e), (next, token, epoch));
                }
                Err(e) => prop_assert!(false, "unexpected {e:?}"),
            }
            match t.head().unwrap() {
                None => prop_assert_eq!(count, 0),
                Some(h) => {
                    prop_assert_eq!(h.seq + 1, count);
                    prop_assert_eq!(h.epoch, epoch);
                }
            }
        }
        if count > 0 {
            prop_assert!(t.verify_all().unwrap().is_some());
        }
    }
}
