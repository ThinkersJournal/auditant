// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fenced appends with a real PersistAnt `Lease`, in two OS processes (ROADMAP row 11).
//!
//! The parent starts two copies of this test binary running `child_fence`, selected by environment
//! variables (a plain `cargo test` run of `child_fence` does nothing). Writer `a` takes the lease,
//! appends one record under its token, then pauses. Writer `b` waits for `a`'s lease to lapse,
//! takes it (a strictly greater token) and, in the real scenario, appends one record. Then `a`
//! wakes and appends again under its old token: it must be refused, and nothing is written.
//! Control: the same run where `b` takes the lease but does not append. The stored epoch is still
//! `a`'s, so `a`'s second append is admitted: the refusal in the real run comes from `b`'s write.
use auditant::*;
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::kv::Lease;
use persistant::registry::{self, Endpoint};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const DB: &str = "AUDITANT_FL_DB";
const SYNC: &str = "AUDITANT_FL_SYNC";
const ROLE: &str = "AUDITANT_FL_ROLE";
const MODE: &str = "AUDITANT_FL_MODE"; // "fenced" or "control"
const LEASE_KEY: &str = "auditant-test-writer";
const TTL: Duration = Duration::from_secs(2);

fn ev(who: &str, n: u64) -> Event {
    Event {
        time: "2026-12-20T00:00:00Z".into(),
        schema: "fl/1".into(),
        key_id: None,
        body: json!({"writer": who, "n": n}),
    }
}

/// Take the lease for `owner` once; `None` while someone else holds it. The fencing token is the
/// number PersistAnt hands out, strictly greater for each later holder of the key.
fn try_acquire(db: &Path, owner: &str) -> Option<u64> {
    let need = |s: &str| CapabilityId::new(s).expect("literal capability id");
    let needs = ProviderNeeds::new(
        vec![
            need("kv.get"),
            need("kv.put_if_absent"),
            need("kv.compare_and_swap"),
            need("lock.lease"),
            need("lock.fencing"),
        ],
        Durability::Process,
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let h = registry::open_named("sqlite", &Endpoint::path(db), &needs)
            .await
            .unwrap();
        // Dropping a `Lease` does not release it: it lapses after `TTL`.
        Lease::acquire(h.kv(), LEASE_KEY, owner, TTL)
            .await
            .unwrap()
            .map(|l| l.token())
    })
}

fn wait_for(path: &Path) -> String {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(120) {
        if let Ok(s) = std::fs::read_to_string(path) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {}", path.display());
}

fn put(path: PathBuf, text: &str) {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).unwrap();
    std::fs::rename(tmp, path).unwrap(); // appears whole
}

#[test]
fn child_fence() {
    let (Some(db), Some(sync), Ok(role), Ok(mode)) = (
        std::env::var_os(DB),
        std::env::var_os(SYNC),
        std::env::var(ROLE),
        std::env::var(MODE),
    ) else {
        return; // not started by the parent: nothing to do
    };
    let (db, sync) = (PathBuf::from(db), PathBuf::from(sync));
    let trail = SqliteTrail::open(&db).unwrap();
    if role == "a" {
        let token = try_acquire(&db, "a").expect("the lease was free");
        trail.emit_fenced(ev("a", 0), token).unwrap();
        put(sync.join("a_token"), &token.to_string());
        let b_token: u64 = wait_for(&sync.join("b_token")).trim().parse().unwrap();
        wait_for(&sync.join("b_done"));
        assert!(
            b_token > token,
            "tokens must increase: {token} then {b_token}"
        );
        // Awake after the pause, still holding the old token.
        let again = trail.emit_fenced(ev("a", 1), token);
        match (mode.as_str(), again) {
            (
                "fenced",
                Err(Error::StaleToken {
                    seq: 2,
                    token: t,
                    epoch,
                }),
            ) if t == token && epoch == b_token => println!("FL-A refused"),
            ("control", Ok(r)) if r.seq == 1 => println!("FL-A admitted"),
            (m, other) => panic!("mode {m}: unexpected result for the stale holder: {other:?}"),
        }
    } else {
        let a_token: u64 = wait_for(&sync.join("a_token")).trim().parse().unwrap();
        let t = Instant::now();
        let token = loop {
            if let Some(token) = try_acquire(&db, "b") {
                break token;
            }
            assert!(
                t.elapsed() < Duration::from_secs(60),
                "the lease never lapsed"
            );
            std::thread::sleep(Duration::from_millis(200));
        };
        assert!(
            token > a_token,
            "tokens must increase: {a_token} then {token}"
        );
        put(sync.join("b_token"), &token.to_string());
        if mode == "fenced" {
            trail.emit_fenced(ev("b", 0), token).unwrap();
        }
        put(sync.join("b_done"), "1");
        println!("FL-B token {token}");
    }
}

fn child(db: &Path, sync: &Path, role: &str, mode: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["child_fence", "--exact", "--nocapture", "--test-threads=1"])
        .env(DB, db)
        .env(SYNC, sync)
        .env(ROLE, role)
        .env(MODE, mode)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

/// Run both writers; return the trail.
fn scenario(mode: &str) -> (tempfile::TempDir, SqliteTrail) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("t.db");
    let sync = dir.path().join("sync");
    std::fs::create_dir(&sync).unwrap();
    drop(SqliteTrail::open(&db).unwrap()); // create the schema once, before the processes start
    let (a, b) = (child(&db, &sync, "a", mode), child(&db, &sync, "b", mode));
    for (name, c) in [("a", a), ("b", b)] {
        let out = c.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "writer {name} failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let trail = SqliteTrail::open(&db).unwrap();
    (dir, trail)
}

#[test]
fn a_lease_holder_that_lost_the_lease_is_refused_and_writes_nothing() {
    let (_dir, trail) = scenario("fenced");
    let head = trail.head().unwrap().unwrap();
    assert_eq!(
        head.seq, 1,
        "a wrote seq 0, b wrote seq 1, a's stale append wrote nothing"
    );
    assert!(
        head.epoch >= 2,
        "the epoch is b's token, above a's (tokens start at 1): {head:?}"
    );
    trail.verify_all().unwrap();
}

#[test]
fn control_the_stale_holder_is_admitted_until_a_newer_holder_has_written() {
    let (_dir, trail) = scenario("control");
    let head = trail.head().unwrap().unwrap();
    assert_eq!(head.seq, 1, "both of a's appends are in");
    assert_eq!(
        head.epoch, 1,
        "the epoch is still a's token (tokens start at 1)"
    );
    trail.verify_all().unwrap();
}
