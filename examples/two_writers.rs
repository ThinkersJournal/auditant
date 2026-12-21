// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writers race on one SQLite trail. A lost race (`Error::Conflict`) is retried with the same token;
//! a refused token (`Error::StaleToken`) means the lease was superseded, so the writer stops.
//!
//! Run: `cargo run --example two_writers`. Writers `a` and `b` share the current token 2 (two
//! threads of one lease holder, so they lose races to each other and retry); writer `c` holds the
//! superseded token 1 and stops at once. Tokens are plain numbers here; a real writer takes them
//! from a PersistAnt `Lease`.
use auditant::{Error, Event, SqliteTrail};
use serde_json::json;
use std::sync::{Arc, Barrier};

const EACH: u64 = 20;

fn event(who: &str, n: u64) -> Event {
    Event {
        time: "2026-12-21T00:00:00Z".into(),
        schema: "login/1".into(),
        key_id: None,
        body: json!({"who": who, "n": n}),
    }
}

/// Append `EACH` events under `token`. Returns (stored, lost races, stopped by a stale token).
fn write(path: &std::path::Path, who: &str, token: u64, start: Arc<Barrier>) -> (u64, u64, bool) {
    let trail = SqliteTrail::open(path).unwrap();
    start.wait();
    let (mut stored, mut lost) = (0, 0);
    while stored < EACH {
        match trail.emit_fenced(event(who, stored), token) {
            Ok(_) => stored += 1,
            Err(Error::Conflict { .. }) => lost += 1, // another writer got there first: retry
            Err(Error::StaleToken { .. }) => return (stored, lost, true), // superseded: stop
            Err(e) => panic!("{who}: {e}"),
        }
    }
    (stored, lost, false)
}

fn main() {
    let dir = std::env::temp_dir().join(format!("auditant-two-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("trail.db");
    let trail = SqliteTrail::open(&path).unwrap();
    // B has already written once, so the trail's epoch is 2 before the race starts.
    trail.emit_fenced(event("b", 99), 2).unwrap();

    let start = Arc::new(Barrier::new(3));
    let spawn = |who: &'static str, token: u64| {
        let (p, s) = (path.clone(), start.clone());
        std::thread::spawn(move || write(&p, who, token, s))
    };
    let (a, b, c) = (spawn("a", 2), spawn("b", 2), spawn("c", 1));
    let (a, b, c) = (a.join().unwrap(), b.join().unwrap(), c.join().unwrap());
    for (who, token, r) in [("a", 2, a), ("b", 2, b), ("c", 1, c)] {
        println!(
            "{who} (token {token}): stored {}, lost {}, stopped {}",
            r.0, r.1, r.2
        );
    }

    assert_eq!(c, (0, 0, true), "the stale writer stores nothing and stops");
    assert_eq!(
        (a.0, a.2),
        (EACH, false),
        "a lost race is retried until a record is stored"
    );
    assert_eq!(
        (b.0, b.2),
        (EACH, false),
        "a lost race is retried until a record is stored"
    );
    trail.verify_all().unwrap();
    let total = 1 + 2 * EACH;
    assert_eq!(trail.head().unwrap().unwrap().seq, total - 1);
    println!("{total} records, chain verifies");
}
