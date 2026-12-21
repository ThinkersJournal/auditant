# auditant

Structured events and an append-only, tamper-evident (hash-chained) audit trail. A pre-1.0 crate on crates.io: a one-hash chain over RFC 8785 canonical JSON (BLAKE3), an in-memory trail, a SQLite-backed trail through PersistAnt, signed
checkpoints, and segments with export. `time` must be UTC RFC 3339 (`...Z`). The plan is `docs/DESIGN.md`; the work list is `ROADMAP.md`.

API docs are on docs.rs. The snippets below are bare statements: put them in a `fn main` (or a test) of a crate whose `Cargo.toml` has `auditant`, `serde_json`, and, where used, `redactant` (with its `derive` feature, `cargo add redactant --features derive`) and `tempfile`.

**Recommended path: `typed_event`.** It builds the record body from a RedactAnt `#[derive(Redact)]` value, storing each field's disposition
instead of withheld values (see "Typed events" below). A hand-built `Event` body is an untyped JSON value stored as given, so on that path
nothing here stops a secret landing in a body.

Add `auditant` and `serde_json` (the example builds its record body with `serde_json::json!`) to `Cargo.toml`; the minimum Rust version is 1.95, edition 2024. The first build is slow because the crate pulls in PersistAnt and its SQL stack even for the in-memory trail. Put the snippet inside `fn main()`; `emit` and `verify` need no trait imports, `verify` returns an error that names the failing record, and `records` is a public field so a test can tamper with it.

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

`SqliteTrail::open` keeps the trail in a SQLite file; with the `postgres` or `mysql` features `open_backend` opens a server through PersistAnt (PostgreSQL 16.15, MySQL 8.4.11 and MariaDB 11.4, id `mariadb`, are the tested servers). `emit_checkpointed` signs a checkpoint every N records, and `verify_against` checks the whole trail against one under the public key; `cargo run --example sqlite_checkpoints` shows it. A checkpoint kept only beside the trail is within the writer's reach: copy it elsewhere for the tail-truncation guarantee. Upgrade notes are in `docs/UPGRADING.md`.

**More than one writer.** `SqliteTrail::emit(event)` appends after the head it reads; `emit_after(head, event)` appends after a head you name. If another writer has already appended after that head, the call returns `Error::Conflict { seq }` and the event is not stored; re-read the head and try again. To fence out a writer that lost its lease, take a PersistAnt lease (`persistant::kv::Lease::acquire(kv, key, owner, ttl).await`, which returns `None` while another owner holds it; `lease.token()` is a `u64`, greater for each later holder of that key) and append with `trail.emit_fenced(event, token)` or `trail.emit_after_fenced(head, event, token)`; both return the stored `Record`. The trail stores the highest token it has accepted. A token below it is refused with the same `Conflict` and nothing is written; an equal or higher token is accepted and becomes the stored one. That stored token stays in the trail: once any fenced append has been made, `emit` and `emit_after` (token 0) are refused for good, so every writer of that trail uses tokens. A stale holder is refused only after a newer holder has appended. Fencing needs a backend that offers `lock.lease` and `lock.fencing` (SQLite, PostgreSQL, MySQL and MariaDB; not a plain-file or object store); the lease test runs on SQLite and the fenced appends themselves are tested on all four. `tests/fence_lease.rs` in the repository runs two processes with a real lease. Appending the same event again after the same head (`emit_after` and `emit_after_fenced`) returns the record already stored, and a different event for that sequence number returns `Conflict`.

Known users: secretant-mcp uses auditant as an extra audit sink (SQLite through PersistAnt). PersistAnt 0.29.10 declares MariaDB's `Process` durability, which is what lets the `mariadb` id open.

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

Runnable programs in `examples/` of the repository or the unpacked crate source (run them from there with `cargo run --example <name>`; CI runs each one and each asserts its result): `mem_trail` (append, verify, an edit caught), `typed_event`, `dynamic_event`, `segments_jsonl` (export and verify a segment), `sqlite_checkpoints` (SQLite trail with signed checkpoints).

## Limits

Three limits, stated up front:

- **Integers in a record body must be within ±(2^53 − 1).** The hash is over RFC 8785 canonical JSON, whose numbers are
  IEEE-754 doubles. A larger integer is refused with `Error::UnsafeInteger`, on append and on verify: store 64-bit ids and
  the like as strings (this includes a kept `u64`/`i64` field in a typed event). A non-integer number is a double: two decimal
  spellings that read as the same double hash the same, so store exact decimals (money, for one) as strings too.
  Version 0.1.5, now yanked, accepted larger integers and could not detect some edits to them.
- **A plain-file trail is not built (blocked on PersistAnt compare-and-swap for blob storage).** The trail's single-writer guard needs compare-and-swap, and PersistAnt's plain-file and
  object-store storage refuses it. The first backend is SQL-backed storage (SQLite) through PersistAnt.
- **No FIPS claim.** The chain hash is BLAKE3, which is not a NIST/FIPS algorithm (and no third-party audit of the crate was found).

Licensed under either of the Apache License, Version 2.0 (`LICENSE-APACHE`) or the MIT licence (`LICENSE-MIT`), at your
option.
