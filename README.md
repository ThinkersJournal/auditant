# auditant

Structured events and an append-only, tamper-evident (hash-chained) audit trail. **Pre-release, unpublished:** slice 1 is a one-hash chain over
RFC 8785 canonical JSON (BLAKE3), an in-memory trail, and a SQLite-backed trail through PersistAnt. `time` must be UTC RFC 3339 (`...Z`). `typed_event` builds the record body from a RedactAnt
`#[derive(Redact)]` value, storing each field's disposition. A hand-built `Event` body is an untyped JSON value stored as given, so on that path nothing here stops a secret landing in a body. The crate name `auditant` is reserved on
crates.io (published 0.0.0); this repository has `publish = false`. The plan is `docs/DESIGN.md`; the work list is `ROADMAP.md`.

Add `auditant` and `serde_json` (the example builds its record body with `serde_json::json!`) to `Cargo.toml`; the minimum Rust version is 1.94, edition 2024. The first build is slow because the crate pulls in PersistAnt and its SQL stack even for the in-memory trail. Put the snippet inside `fn main()`; `emit` and `verify` need no trait imports, `verify` returns an error that names the failing record, and `records` is a public field so a test can tamper with it.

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

Two limits, stated up front:

- **A plain-file trail is impossible for now.** The trail's single-writer guard needs compare-and-swap, and PersistAnt's plain-file and
  object-store storage refuses it. The first backend is SQL-backed storage (SQLite) through PersistAnt.
- **No FIPS claim.** The chain hash is BLAKE3, which is not a NIST/FIPS algorithm (and no third-party audit of the crate was found).

Licensed under either of the Apache License, Version 2.0 (`LICENSE-APACHE`) or the MIT licence (`LICENSE-MIT`), at your
option.
