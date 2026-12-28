# auditant

Structured events and an append-only, tamper-evident (hash-chained) audit trail. A pre-1.0 crate on crates.io: a one-hash chain over RFC 8785 canonical JSON (BLAKE3), an in-memory trail, a SQLite-backed trail through PersistAnt, signed
checkpoints, and segments with export. `time` must be UTC RFC 3339 (`...Z`). The plan is `docs/DESIGN.md`; the work list is `ROADMAP.md`.

API docs are on docs.rs. The snippets below are bare statements: put them in a `fn main` (or a test) of a crate whose `Cargo.toml` has `auditant` (`cargo add auditant`), `serde_json`, and, where used, `redactant` (with its `derive` feature, `cargo add redactant --features derive`) and `tempfile`.

**Recommended path: `typed_event`.** It builds the record body from a RedactAnt `#[derive(Redact)]` value, storing each field's disposition
instead of withheld values (see "Typed events" below). A hand-built `Event` body is an untyped JSON value stored as given, so on that path
nothing here stops a secret landing in a body.

Add `auditant` and `serde_json` (the example builds its record body with `serde_json::json!`) to `Cargo.toml` (the current version of `auditant` is on its crates.io page, https://crates.io/crates/auditant, and `cargo add auditant` takes it); the minimum Rust version is 1.95, edition 2024. The first build is slow because the crate pulls in PersistAnt and its SQL stack even for the in-memory trail. Put the snippet inside `fn main()`; `emit` and `verify` need no trait imports, `verify` returns an error that names the failing record, and `records` is a public field so a test can tamper with it.

```rust
use auditant::{verify, Event, MemTrail};
use serde_json::json;

let mut trail = MemTrail::default();
trail.emit(Event {
    time: "2026-11-19T00:00:00Z".into(),
    schema: "login/1".into(),
    key_id: None,
    body: json!({"actor": "u1", "outcome": "ok"}),
}).unwrap();

assert!(verify(&trail.records).is_ok());

// Editing a stored record is detected at that record.
trail.records[0].body["outcome"] = json!("denied");
assert!(verify(&trail.records).is_err());
```

## Typed events (recommended)

Also add `redactant` with its `derive` feature (`cargo add redactant --features derive`). A `#[redact(keep)]` field is stored; a `#[redact]` field or a `Secret` is recorded only as redacted.

```rust
use auditant::{typed_event, verify, MemTrail};
use redactant::{Context, Redact, Secret};

#[derive(Redact)]
struct Login {
    #[redact(keep)]
    role: String,
    password: Secret<String>,
}

let login = Login { role: "admin".into(), password: Secret::new("hunter2".into()) };
let mut trail = MemTrail::default();
trail
    .emit(typed_event("2026-11-19T00:00:00Z", &login, &Context::without_key()).unwrap())
    .unwrap();

assert!(verify(&trail.records).is_ok());
let body = trail.records[0].body.to_string();
assert!(body.contains("admin") && !body.contains("hunter2"));
```

## Dynamic events

When the fields are not known at compile time, `DynamicEvent` builds the same body from calls that each name a disposition: `redact(path)`, `fingerprint(path, bytes)` (redacted when the context holds no key) or `keep(path, &value)`. Only `keep` stores a value, and nothing checks that the value is safe to keep: that is your decision at each call. An empty schema or path, or a path given twice, makes `build` return an error.

```rust
use auditant::{verify, DynamicEvent, MemTrail};
use redactant::Context;

let cx = Context::without_key();
let ev = DynamicEvent::new("login/1", &cx)
    .keep("role", "admin")
    .redact("password")
    .build("2026-12-18T00:00:00Z")
    .unwrap();
let mut trail = MemTrail::default();
trail.emit(ev).unwrap();
assert!(verify(&trail.records).is_ok());
assert!(!trail.records[0].body.to_string().contains("hunter2"));
```

## Storage, checkpoints and who uses it

`SqliteTrail::open` keeps the trail in a SQLite file; with the `postgres` or `mysql` features `open_backend` opens a server through PersistAnt (PostgreSQL 16.15, MySQL 8.4.11 and MariaDB 11.4, id `mariadb`, are the tested servers). `emit_checkpointed` signs a checkpoint every N records (`emit_checkpointed_fenced` does the same under a fencing token, see "More than one writer"), and `verify_against` checks the whole trail against one under the public key; `cargo run --example sqlite_checkpoints` shows it. A checkpoint kept only beside the trail is within the writer's reach: copy it elsewhere for the tail-truncation guarantee. Upgrade notes are in `docs/UPGRADING.md`.

To drop old records, take a signed checkpoint at the newest record you want to remove (the record is deleted with the older ones; the checkpoint itself is kept as the anchor, which stands in for them) (`Checkpoint::sign(&record, time, &signing_key)?` returns a `Checkpoint`; `record` is a `Record` from `trail.export_segment(seq, seq)?.records`, with public `seq` and `hash` fields; `time` is UTC RFC 3339) and call `trail.prune(&checkpoint, &verifying_key)?` (a `&self` method; `verifying_key` is a `&VerifyingKey`): it checks the signature and the chain up to that record, stores the checkpoint as the trail's anchor (`trail.anchor()?` returns an `Option<Checkpoint>`), removes the records up to and including it, and returns how many it removed as a `u64`. The head record is never removed. `trail.verify_anchored(&verifying_key)?` then verifies the anchor's signature and every remaining record from it to the head, and returns the head hash. `verify_all` on a pruned trail returns `Error::Pruned { anchor_seq }` rather than a result about a partial trail; on a trail that was never pruned it behaves as before. A checkpoint at or before the current anchor is refused with `Pruned`, one at or past the head with `Truncated`, one signed by another key with `BadSignature`, and one that does not match the stored record with `CheckpointMismatch`.

```rust
use auditant::{Checkpoint, Error, Event, SigningKey, SqliteTrail};
use serde_json::json;

let dir = tempfile::tempdir().unwrap();
let trail = SqliteTrail::open(&dir.path().join("trail.db")).unwrap();
let key = SigningKey::from_bytes(&[7; 32]);
for n in 0..6u64 {
    let ev = Event { time: format!("2026-12-17T00:00:{n:02}Z"), schema: "login/1".into(), key_id: None, body: json!({"n": n}) };
    trail.emit(ev).unwrap();
}
// A checkpoint at seq 2 (the range is inclusive: export_segment(2, 2) is the one record with seq 2).
let record = trail.export_segment(2, 2).unwrap().records.remove(0);
let checkpoint = Checkpoint::sign(&record, "2026-12-17T01:00:00Z", &key).unwrap();
// Prune removes seq 0, 1 and 2 and returns 3.
assert_eq!(trail.prune(&checkpoint, &key.verifying_key()).unwrap(), 3);
// verify_anchored checks seq 3..=5 from the anchor and returns the head hash; verify_all refuses a pruned trail.
assert_eq!(trail.verify_anchored(&key.verifying_key()).unwrap().unwrap(), trail.head().unwrap().unwrap().hash);
assert_eq!(trail.verify_all(), Err(Error::Pruned { anchor_seq: 2 }));
// A checkpoint at the head (seq 5) is refused with `Error::Truncated { checkpoint_seq: 5, trail_len: 5 }` (`trail_len` is the head's `seq`, 5); nothing more is removed.
let head_record = trail.export_segment(5, 5).unwrap().records.remove(0);
let at_head = Checkpoint::sign(&head_record, "2026-12-17T02:00:00Z", &key).unwrap();
assert_eq!(trail.prune(&at_head, &key.verifying_key()), Err(Error::Truncated { checkpoint_seq: 5, trail_len: 5 }));
```

**More than one writer.** `SqliteTrail::emit(event)` appends after the head it reads. `emit_after(head: Option<Head>, event)` appends after a head you name (`trail.head()` returns `Result<Option<Head>, Error>`: `None` for an empty trail, else a `Head { seq: u64, hash: String, epoch: u64 }`; pass `trail.head()?` straight through, by value; to chain appends, read the head again after each one, since the `Record` an append returns is not a `Head`). If another writer has already appended after that head, either call returns `Error::Conflict { seq }`, where `seq` is the next sequence number (`head.seq + 1`, or 0 on an empty trail), and the event is not stored: read the head again and retry.

To fence out a writer whose lease lapsed, hold a PersistAnt lease and pass its fencing token (a `u64`, greater for each later holder of the key) to `emit_fenced(event, token)` or `emit_after_fenced(head: Option<Head>, event, token)`; both return the stored `Record`. `emit_fenced` reads the head itself, as `emit` does, so a plain loop retries it after a `Conflict`; `emit_after_fenced` takes the head you name, as `emit_after` does. The lease comes from PersistAnt's own handle on the same database (an async API; add `persistant` and an async runtime such as `tokio` to your `Cargo.toml`). The trail records the highest token it has accepted as `Head::epoch`; one `emit_fenced(event, N)` puts a trail at epoch N, with or without a lease (it stores a record, so it takes a sequence number). `MemTrail`, `SqliteTrail` (every backend, since `open_backend` returns the same type), `Record`, `Event`, `Head`, `Checkpoint`, `Segment` and `Error` are all `Send` and `Sync`, so a trail can be shared between threads or opened once per thread (a compile-time test pins this). `trail.verify_all()` checks the whole stored trail against its stored head and returns `Result<Option<String>, Error>`: the head hash, or `None` for an empty trail.

```rust,no_run
use auditant::{Event, SqliteTrail};
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::kv::Lease;
use persistant::registry::{self, Endpoint};
use serde_json::json;
use std::time::Duration;

async fn append_under_a_lease() {
    let path = std::path::Path::new("audit.db");
    let trail = SqliteTrail::open(path).unwrap();
    let need = |s: &str| CapabilityId::new(s).unwrap();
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
    let handle = registry::open_named("sqlite", &Endpoint::path(path), &needs)
        .await
        .unwrap();
    // `None` while another owner holds the lease on this key; it lapses after the ttl.
    let lease = Lease::acquire(handle.kv(), "audit-writer", "writer-1", Duration::from_secs(30))
        .await
        .unwrap()
        .expect("another owner holds the lease");
    let event = Event {
        time: "2026-12-21T00:00:00Z".into(),
        schema: "login/1".into(),
        key_id: None,
        body: json!({"actor": "u1", "outcome": "ok"}),
    };
    // `lease.token()` is a `u64`; the event `time` is UTC RFC 3339 (`...Z`).
    trail.emit_fenced(event, lease.token()).unwrap();
}
```

How the fence behaves:
- The trail stores the highest token it has accepted (`Head::epoch`, read with `trail.head()?`). A token equal to it is accepted, so the current holder appends repeatedly; a higher token takes over; a lower token is refused with `Error::StaleToken { seq, token, epoch }` (the sequence number the append wanted, the token you passed, the stored token; each a `u64`) and nothing is written.
- A stale holder is refused only after a newer holder has appended: until then the stored token is still the old one.
- The stored token stays in the trail. Once any fenced append has been made, `emit`, `emit_after` and `emit_checkpointed` (they use token 0) are refused with `StaleToken { token: 0, .. }`, so every writer of that trail passes a token.
- `Conflict { seq }` is a lost race: another writer appended first, so read the head and retry with the same token. `StaleToken` means your lease was superseded: take the lease again (you get a higher token; with a plain counter instead of a lease, use `epoch + 1` from the error, which only suits one writer taking over, since writers that all do this keep superseding each other) and retry with it; the same token never succeeds. Appends take the `Event` by value, so clone it (`Event` is `Clone`) if you may retry; `Record` implements `Debug`, `Clone` and `PartialEq`. Import the error type with `use auditant::Error`. It implements `Debug`, `Display`, `Clone` and `PartialEq`, has struct variants (`Error::StaleToken { seq, token, epoch }`, `Error::Conflict { seq }`) whose fields are public and unit variants such as `Error::BadSignature`, and is `#[non_exhaustive]`, so keep a `_` arm in a `match` on it. The number of records in a trail is `head.seq + 1` (`seq` counts from 0; no head means none). The `stale_token` example (`cargo run --example stale_token`) is this retry loop for one writer, and `two_writers` has several threads racing.
- Keep the lease alive while you write (`lease.renew(ttl).await`): a lapsed lease is noticed only when a newer holder has appended, as above.
- `emit_checkpointed_fenced(event, every, time, &signer, token)` (`every: u64`, at least 1; `time: &str`; `signer: &SigningKey`; `token: u64`) is `emit_checkpointed` under a token: it returns `(Record, Option<Checkpoint>)`, and a stale token is refused with `StaleToken` before anything is appended or signed. A `Conflict` comes from the append, so nothing was stored and you can call it again; an error from signing or storing the checkpoint comes after the record is stored, so calling again appends a second record. The `Option<Checkpoint>` is `Some` exactly when the appended record's `seq + 1` is a multiple of `every`; it covers that record (same `seq` and `hash`), and that checkpoint can be passed straight to `trail.verify_against(&checkpoint, &signer.verifying_key())`, which returns the head hash (`Result<Option<String>, Error>`). `Checkpoint { seq: u64, hash: String, time: String, sig: String }` has public fields and implements `Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize` and `Deserialize`; `trail.latest_checkpoint()?` returns the last one stored, as an `Option`. Import them from the crate root: `use auditant::{Checkpoint, SigningKey, VerifyingKey};`. A new signing key is 32 random bytes from your operating system's random source (for example `rand::random::<[u8; 32]>()` with the `rand` crate) passed to `SigningKey::from_bytes`. Verifying with a key that did not sign it returns `Error::BadSignature`.
- Appending the same event (equal `time`, `schema`, `key_id` and `body`) after the same head again (`emit_after`, `emit_after_fenced`) returns the record already stored. The token is compared with the stored epoch, whatever epoch the head you pass carries: once a newer holder has written, a repeat with a lower token is refused with `StaleToken` before anything is written. A different event for that sequence number is a `Conflict`.
- Fencing needs a backend with `lock.lease` and `lock.fencing` (SQLite, PostgreSQL, MySQL and MariaDB; plain-file storage (`fs`) is refused when the lease handle is opened; object stores were not tried). The code above is tested on SQLite; the fenced appends themselves are tested on all four, and `tests/fence_lease.rs` runs two processes with a real lease.

Known users: secretant-mcp uses auditant as an extra audit sink (SQLite through PersistAnt). PersistAnt declares MariaDB's `Process` durability, which is what lets the `mariadb` id open (the `mariadb_trail` test opens it).

The SQLite path needs no extra feature; the program below also uses `tempfile` (`cargo add tempfile`). It is the whole flow. `every` must be at least 1; 0 is refused.

```rust
use auditant::{Event, SigningKey, SqliteTrail};
use serde_json::json;

let dir = tempfile::tempdir().unwrap();
let trail = SqliteTrail::open(&dir.path().join("trail.db")).unwrap(); // &Path; emit takes &self
let key = SigningKey::from_bytes(&[7; 32]); // re-exported from ed25519-dalek; keep the real key elsewhere

for n in 0..4u64 {
    let ev = Event {
        time: format!("2026-12-17T00:00:{n:02}Z"),
        schema: "login/1".into(),
        key_id: None, // no key id recorded
        body: json!({"actor": "u1", "n": n}),
    };
    // every = 2: a checkpoint when seq + 1 is a multiple of 2 (the records with `seq` 1 and 3); `time` is yours, UTC RFC 3339
    let (_record, _checkpoint) = trail.emit_checkpointed(ev, 2, "2026-12-17T01:00:00Z", &key).unwrap();
}
let latest = trail.latest_checkpoint().unwrap().unwrap();
let head_hash = trail.verify_against(&latest, &key.verifying_key()).unwrap(); // Option<String>: the head hash
assert!(head_hash.is_some());
```

## Examples

Runnable programs in `examples/` of the repository or the unpacked crate source (run them from there with `cargo run --example <name>`; CI runs each one and each asserts its result): `quickstart` (the shortest use), `mem_trail` (append, verify, an edit caught), `typed_event`, `dynamic_event`, `segments_jsonl` (export and verify a segment), `sqlite_checkpoints` (SQLite trail with signed checkpoints), `stale_token` (one writer retrying after a refused fencing token) and `two_writers` (threads racing, a lost race retried, a stale holder stopping).

## Limits

Three limits, stated up front:

- **Integers in a record body must be within ±(2^53 − 1).** The hash is over RFC 8785 canonical JSON, whose numbers are
  IEEE-754 doubles. A larger integer is refused with `Error::UnsafeInteger`, on append and on verify: store 64-bit ids and
  the like as strings (this includes a kept `u64`/`i64` field in a typed event). A non-integer number is a double: two decimal
  spellings that read as the same double hash the same, so store exact decimals (money, for one) as strings too.
  Version 0.1.5, now yanked, accepted larger integers and could not detect some edits to them.
- **A plain-file trail is not a supported backend.** The only backend is SQL-backed storage (SQLite, PostgreSQL, MySQL, MariaDB) through PersistAnt. A plain-file trail exists only as test code: `src/plain.rs` is compiled under `cfg(test)` or the private `__plain` feature (`src/lib.rs:29-31`) and its module is not public; a doctest in `src/lib.rs` fails to compile a use of it. The trail's single-writer guard needs compare-and-swap, which PersistAnt's plain-file storage (`fs`) refuses; the test-only version uses `create_exclusive` instead. Object-store storage was not tried. The earlier wording ("A plain-file trail is not built") was incorrect; it now says that a plain-file trail exists only as test code.
- **No FIPS claim.** The chain hash is BLAKE3, which is not a NIST/FIPS algorithm (and, as of 2026-12-26, we know of no third-party audit of the crate).

Licensed under either of the Apache License, Version 2.0 (`LICENSE-APACHE`) or the MIT licence (`LICENSE-MIT`), at your
option.
