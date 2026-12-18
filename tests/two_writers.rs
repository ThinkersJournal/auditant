// SPDX-License-Identifier: MIT OR Apache-2.0
//! Property test (ROADMAP row 5): two handles on one SQLite trail append from the same observed
//! head. Exactly one of them stores the record for that sequence number; the other gets
//! `Error::Conflict`, whatever the events are, and the trail still verifies with no sequence
//! number twice.
use auditant::*;
use proptest::prelude::*;
use serde_json::json;

fn ev(who: &str, n: u64, text: &str) -> Event {
    Event {
        time: "2026-12-18T00:00:00Z".into(),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"who": who, "n": n, "text": text}),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn a_loser_racing_for_the_same_seq_gets_conflict_and_the_trail_stays_valid(
        rounds in proptest::collection::vec(("\\PC{0,8}", "\\PC{0,8}", any::<bool>()), 1..8)
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let a = SqliteTrail::open(&path).unwrap();
        let b = SqliteTrail::open(&path).unwrap();
        let mut stored = 0u64;
        for (n, (ta, tb, a_first)) in rounds.iter().enumerate() {
            let head = a.head().unwrap();
            let (first, second, f1, f2) = if *a_first {
                (&a, &b, ev("a", n as u64, ta), ev("b", n as u64, tb))
            } else {
                (&b, &a, ev("b", n as u64, tb), ev("a", n as u64, ta))
            };
            let won = first.emit_after(head.clone(), f1).unwrap();
            let lost = second.emit_after(head, f2);
            prop_assert!(matches!(lost, Err(Error::Conflict { .. })), "the loser must get Conflict");
            stored += 1;
            let h = a.head().unwrap().unwrap();
            prop_assert_eq!(h.seq, won.seq);
            prop_assert_eq!(h.hash, won.hash);
        }
        let head = a.head().unwrap().unwrap();
        prop_assert_eq!(a.verify_all().unwrap(), Some(head.hash));
        prop_assert_eq!(head.seq + 1, stored);
    }
}
