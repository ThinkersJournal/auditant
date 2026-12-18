// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two OS processes append to one SQLite trail at the same time (ROADMAP row 23). The parent
//! starts two copies of this test binary running `child_writer` (selected by environment
//! variables, so a plain `cargo test` run of `child_writer` does nothing). Each child appends until
//! it has won `WINS` records, retrying when it loses a race (`Error::Conflict`). The parent then
//! checks that no sequence number was won twice, that together they won exactly `2 * WINS` of
//! `0..2 * WINS`, and that the whole trail verifies.
use auditant::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::process::Command;

const WINS: u64 = 60;
const DB: &str = "AUDITANT_XP_DB";
const ID: &str = "AUDITANT_XP_ID";

#[test]
fn child_writer() {
    let (Some(db), Some(id)) = (std::env::var_os(DB), std::env::var(ID).ok()) else {
        return; // not started by the parent: nothing to do
    };
    let mut t = SqliteTrail::open(std::path::Path::new(&db)).unwrap();
    let (mut won, mut conflicts) = (vec![], 0u64);
    while (won.len() as u64) < WINS {
        let n = won.len() as u64;
        if n.is_multiple_of(4) {
            // reopen while the other process is appending: `open` runs crash recovery, which must
            // leave a record this writer stored alone
            t = SqliteTrail::open(std::path::Path::new(&db)).unwrap();
        }
        let ev = Event {
            time: "2026-12-18T00:00:00Z".into(),
            schema: "xp/1".into(),
            key_id: None,
            body: json!({"writer": id, "n": n}),
        };
        match t.emit(ev) {
            Ok(r) => won.push(r.seq),
            Err(Error::Conflict { .. }) => conflicts += 1,
            Err(e) => panic!("writer {id}: {e}"),
        }
    }
    println!("XP-WON {id} {won:?}");
    println!("XP-CONFLICTS {id} {conflicts}");
}

fn run_child(db: &std::path::Path, id: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["child_writer", "--exact", "--nocapture", "--test-threads=1"])
        .env(DB, db)
        .env(ID, id)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

fn parse(out: &str, tag: &str) -> String {
    out.lines()
        .find_map(|l| l.find(tag).map(|i| &l[i + tag.len()..])) // the harness may put "test child_writer ... " first
        .unwrap_or_else(|| panic!("no {tag} line in child output:\n{out}"))
        .to_string()
}

#[test]
fn two_processes_never_win_the_same_sequence_number() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("t.db");
    drop(SqliteTrail::open(&db).unwrap()); // create the schema once, before the race
    let (a, b) = (run_child(&db, "a"), run_child(&db, "b"));
    let mut all = BTreeSet::new();
    let mut total = 0usize;
    let mut conflicts = 0u64;
    for child in [a, b] {
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "a writer failed");
        let text = String::from_utf8(out.stdout).unwrap();
        let won = parse(&text, "XP-WON ");
        let list = won[won.find('[').unwrap() + 1..won.rfind(']').unwrap()].to_string();
        for s in list.split(',').map(|x| x.trim().parse::<u64>().unwrap()) {
            total += 1;
            all.insert(s);
        }
        conflicts += parse(&text, "XP-CONFLICTS ")
            .rsplit(' ')
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap();
    }
    eprintln!("cross-process: {total} wins, {conflicts} lost races");
    assert_eq!(total as u64, 2 * WINS);
    assert_eq!(all.len(), total, "a sequence number was won twice");
    assert_eq!(all, (0..2 * WINS).collect::<BTreeSet<_>>(), "a gap");
    let t = SqliteTrail::open(&db).unwrap();
    assert_eq!(t.head().unwrap().unwrap().seq, 2 * WINS - 1);
    t.verify_all().unwrap();
}
