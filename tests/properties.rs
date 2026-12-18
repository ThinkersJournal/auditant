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
