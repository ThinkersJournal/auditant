// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fenced appends and a refused token: a writer whose lease was superseded gets
//! `Error::StaleToken { seq, token, epoch }`, takes the lease again (a higher token) and appends.
//! A lost race (`Error::Conflict`) is retried with the same token.
//!
//! Run: `cargo run --example stale_token`. The tokens are plain numbers here; a real writer takes
//! them from a PersistAnt `Lease` (`lease.token()`), which is greater for each later holder.
use auditant::{Error, Event, Record, SigningKey, SqliteTrail};
use serde_json::json;

fn event(n: u64) -> Event {
    Event {
        time: format!("2026-12-21T00:00:{n:02}Z"),
        schema: "login/1".into(),
        key_id: None,
        body: json!({"actor": "u1", "outcome": "ok", "n": n}),
    }
}

/// Append under `token`; on a stale token take the lease again with `relock`; on a lost race retry.
fn append(
    trail: &SqliteTrail,
    ev: Event,
    token: &mut u64,
    relock: &mut impl FnMut(u64) -> u64,
) -> Record {
    for _ in 0..10 {
        match trail.emit_fenced(ev.clone(), *token) {
            Ok(r) => return r,
            Err(Error::StaleToken { epoch, .. }) => *token = relock(epoch),
            Err(Error::Conflict { .. }) => {}
            Err(e) => panic!("append failed: {e}"),
        }
    }
    panic!("gave up after 10 attempts");
}

fn main() {
    let dir = std::env::temp_dir().join(format!("auditant-stale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let trail = SqliteTrail::open(&dir.join("trail.db")).unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);

    // Holder A has token 1 and appends; holder B takes over with token 2 and appends.
    let mut a = 1u64;
    let mut b = 2u64;
    let mut relock = |epoch: u64| epoch + 1;
    assert_eq!(append(&trail, event(0), &mut a, &mut relock).seq, 0);
    assert_eq!(append(&trail, event(1), &mut b, &mut relock).seq, 1);

    // A is stale now: the trail says so with both numbers, and writes nothing.
    match trail.emit_fenced(event(2), a) {
        Err(Error::StaleToken { seq, token, epoch }) => {
            assert_eq!((seq, token, epoch), (2, 1, 2));
            println!("record {seq} refused: token {token} is below the epoch {epoch}");
        }
        other => panic!("expected StaleToken, got {other:?}"),
    }
    assert_eq!(trail.head().unwrap().unwrap().seq, 1);

    // The retry loop takes the lease again and appends.
    let r = append(&trail, event(2), &mut a, &mut relock);
    assert_eq!((r.seq, a), (2, 3));

    // A fenced writer can sign checkpoints: every second record here.
    let (r, cp) = trail
        .emit_checkpointed_fenced(event(3), 2, "2026-12-21T01:00:00Z", &key, a)
        .unwrap();
    assert_eq!((r.seq, cp.is_some()), (3, true));
    trail.verify_all().unwrap();
    println!("4 records, chain verifies");
}
