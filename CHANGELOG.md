# Changelog

## 0.8.2 - 2026-12-29 (allocated by pm-assist; docs only)

- README: retry, trait and variant details for fenced appends.

## 0.8.1 - 2026-12-28 (allocated by pm-assist; additive)

- New: `SqliteTrail::prune(&checkpoint, &verifying_key)` removes the records up to a signed checkpoint and stores that checkpoint as the trail's anchor; `anchor()` returns it and `verify_anchored(&verifying_key)` verifies the remaining records from it to the head. `verify_all` on a pruned trail returns the new `Error::Pruned { anchor_seq }`; on a trail that was never pruned it gives the result it always gave.

## 0.8.0 - 2026-12-27 (allocated by pm-assist; behaviour change: verify_all reports a missing or mismatched head)

- `verify_all` now checks the stored head, so a trail with missing records at either end is reported: it returns `Error::Corrupt` where it used to return `Ok`. It also returns `Error::Corrupt` when the record at the head's `seq` is not the one the head's hash names. In versions 0.2.0 through 0.7.1, `verify_all` did not report records deleted from the start or end of the trail.

## 0.7.3 - 2026-12-26 (allocated by pm-assist; tests and docs, not breaking)

- Plain-file trail tests, mutation record and open-rows update; no API change.

## 0.7.2 - 2026-12-25 (allocated by pm-assist; tests, docs and dependency floors, not breaking)

- Requires redactant 0.1.25 or newer.

## 0.7.1 - 2026-12-24 (allocated by pm-assist)

- The guard now checks the stored epoch before writing.

## 0.7.0 - 2026-12-24 (allocated by pm-assist; BREAKING)

- **Breaking:** `Error` is `#[non_exhaustive]` and has a new variant `StaleToken { seq, token, epoch }`: a fencing token below the trail's stored epoch is refused with it; `Conflict` is for a lost race only. `emit` and `emit_after` (token 0) on a fenced trail return `StaleToken { token: 0, .. }`.
- New: `SqliteTrail::emit_checkpointed_fenced(event, every, time, signer, token)`.

## 0.6.1 - 2026-12-23 (allocated by pm-assist; docs and records only, not breaking)

- Docs: README section on fenced appends and several writers (a complete example, how to tell a lost race from a refused token, checkpoints on a fenced trail); mutation records for `src/fence.rs` (5 of 5 caught), `src/plain.rs` and `src/checkpoint.rs` (24 of 25 caught, 1 unviable); the design note for the next error variant.

## 0.6.0 - 2026-12-21 (allocated by pm-assist; Breaking: pre-1.0 minor bump)

- Checkpoints: the hex fields (key, signature) accept hex digits only; a sign such as `+` is refused.
- Tests: fenced appends on the server backends, a two-process test with a real PersistAnt lease, property tests for segments and the fenced path; `persistant` 0.30.21.

## 0.5.0 - 2026-12-20 (allocated by pm-assist; Breaking: pre-1.0 minor bump)

- `emit_after` with the same event after the same head again returns the record already stored (one append); a different event for that sequence number still conflicts.
- **Breaking (struct literal):** `Head` has a new public field `epoch`. A head stored by an earlier version reads as epoch 0 and its bytes are unchanged; code that builds a `Head` with a struct literal must add `epoch: 0`.
- New: `SqliteTrail::emit_fenced` and `emit_after_fenced` take a fencing token (PersistAnt `Lease::token`); a token below the head's epoch is refused with `Conflict` and nothing is written. `emit` and `emit_after` use token 0.

## 0.4.10 - 2026-12-19 (allocated by pm-assist; examples, tests and docs, not breaking)

- Examples: `mem_trail` and `typed_event`; CI runs every example. README `Examples` section.
- Docs: `docs/YANK-POLICY.md`, ROADMAP row 26 (MSRV measured), full mutation rerun in `docs/MUTATION-RECORD.md`. No library change.

## 0.4.9 - 2026-12-18 (allocated by pm-assist; tests and docs, not breaking)

- `SqliteTrail::open` no longer reports a `Conflict` for a record this writer stored; a different writer's record at the same sequence number still conflicts.
- README: one sentence about `every` reworded.

## 0.4.8 - 2026-12-18 (allocated by pm-assist; fix, not breaking)

- **Fix:** `SqliteTrail::open` no longer reports a `Conflict` for a record this writer stored, and `emit` no longer returns `Conflict` for a record it stored. A different writer's record at the same sequence number still conflicts.
- Tests and docs: property tests over the verifier, a two-process append test, `docs/OPEN-ROWS.md` (rows 11 and 12 decisions), two more examples, a test-only plain-file trail (no public API).

## 0.4.7 - 2026-12-18 (allocated by pm-assist; dependency update, not breaking)

- Dependencies: `persistant` 0.30.20, `serde` 1.0.230 and `serde_json` 1.0.157 as minimum versions; CI repinned to the current portfolio workflow. No behaviour change.

## 0.4.6 - 2026-12-18 (allocated by pm-assist; docs only, not breaking)

- Mutation record for `src/dynamic.rs` at `--jobs 1`. Docs only.

## 0.4.5 - 2026-12-18 (allocated by pm-assist; additive, not breaking)

- `DynamicEvent`: events fed from a map, with a named disposition per field (ROADMAP row 14). A new public type; no `Error` variant added, no existing item changed.

## 0.4.4 - 2026-12-18 (allocated by pm-assist; tests and docs only, not breaking)

- Nine tests for the mutants the mutation record listed as missed, and a `--jobs 1` rerun of the affected functions recorded in docs/MUTATION-RECORD.md. No library change.

## 0.4.3 - 2026-12-17 (allocated by pm-assist; docs only, not breaking)

- Docs: mutation-testing record (188 mutants) and a ROADMAP follow-up row. No code change.

## 0.4.2 - 2026-12-17 (allocated by pm-assist; docs only, not breaking)

- Docs: README fixes found by a fresh-eyes trial, with the trial record in docs/FRESH-EYES-TRIAL.md. No code change.

## 0.4.1 - 2026-12-17 (allocated by pm-assist; docs and docs.rs metadata only, not breaking)

- Docs: README, UPGRADING and a SQLite checkpoints example; docs.rs builds with all features. No code change.

## 0.4.0 - 2026-12-17 (allocated by pm-assist; **Breaking**: minimum Rust version 1.95)

- **Breaking:** the minimum supported Rust version is now 1.95 (was 1.94).
- `persistant` 0.28.11 -> 0.30.2, `redactant` 0.1.17 -> 0.1.21, `erased-serde` 0.4.11 -> 0.4.12.
- CI: the backends job also runs against MariaDB 11.4; the MSRV job uses 1.95.

## 0.3.3 - 2026-12-17 (allocated by pm-assist; CI only)

- CI: the `deny` job's cargo-deny action is repinned to the composite action's fixed defaults (`--all-features`, the Docker action's argument order).

## 0.3.2 - 2026-12-17 (allocated by pm-assist; not breaking)

- CI: the `deny` job runs cargo-deny from the checksummed release binary of CodeRipper's composite action (no Docker Hub pull).

## 0.3.1 - 2026-12-15 (allocated by pm-assist; not breaking)

- `SqliteTrail::write_checkpoint`, `checkpoint`, `latest_checkpoint`, `emit_checkpointed` (signs and stores a checkpoint every N records) and `verify_against`.

## 0.3.0 - 2026-12-14 (allocated by pm-assist; **BREAKING** for `postgres` / `mysql` users)

- `persistant` requirement 0.18.30 to 0.28.11.
- **Breaking:** a `postgres` or `mysql` URL that names no TLS mode now requires TLS. For a server without TLS add
  `?sslmode=disable` (MySQL `?ssl-mode=DISABLED`). `require` does not check the certificate.
- **Breaking:** the re-exported `Endpoint` is now the PersistAnt 0.28 type.
- SQLite trails written by 0.2.2 open, verify and accept appends unchanged.
- The `RUSTSEC-2026-0543` ignore is removed: `chrono` is no longer in the dependency tree.
- Lock update, including `serde` 1.0.230 and `serde_json` 1.0.157.

## 0.2.2 - 2026-12-04 (allocated by pm-assist; advisory renewal only; not breaking)

- `deny.toml`: the RUSTSEC-2026-0543 ignore is renewed once, to 2027-01-16.

## 0.2.1 - 2026-12-04 (allocated by pm-assist; lock update; not breaking)

- Lock: persistant family 0.18.30 to 0.18.38, plus six other lock bumps (capant, cc, rustls and others). The chrono ignore (`RUSTSEC-2026-0543`) is still needed.

## 0.2.0 - 2026-12-03 (allocated by pm-assist; **BREAKING**: security fix)

- **Security fix:** in 0.1.5 (yanked) a body integer beyond 2^53 was rounded in the canonical form, so editing it to a
  neighbouring value (9007199254740992 to 9007199254740993) still passed `verify`.
- **Breaking:** a body integer outside ±(2^53 − 1) is now refused on append and on verify with the new
  `Error::UnsafeInteger`. Store such values as strings.
- Added tests: RFC 8785 sample, sorting and number vectors (`tests/jcs.rs`).

## 0.1.5 - 2026-12-03 (allocated by pm-assist; first release)

The first published release (earlier entries were never published; crates.io held only the 0.0.0 placeholder). It contains:

- The record chain: one BLAKE3 hash per record over RFC 8785 canonical JSON (`Record`, `Event`, `next_record`, `verify`).
- `MemTrail`, an in-memory trail.
- `SqliteTrail`, backed by SQLite through PersistAnt; `postgres` and `mysql` features for those server backends.
- Signed checkpoints (Ed25519): `Checkpoint`, `CheckpointSigner`.
- Segments and JSONL export/import: `Segment`, `segments`, `verify_segment`.
- `typed_event`, building an event from a RedactAnt `#[derive(Redact)]` value (the recommended path). A hand-built `Event` body is stored as given.
- Packaging: `publish = false` removed.

## 0.1.4 - 2026-12-02 (allocated by pm-assist; lock only: curve25519-dalek 5.0.0 to 5.1.0 for RUSTSEC-2026-0620; no code change)

- Dependencies: `Cargo.lock` takes `curve25519-dalek` 5.1.0, the patched version. No source or API change.

## 0.1.3 - 2026-11-26 (allocated by pm-assist; CI only: portfolio workflow pinned to coderipper 467fd259, 0.48.1; no code change; not breaking)

## 0.1.2 - 2026-11-25 (allocated by pm-assist; segments and export, rows 13/15/18/19)

- Added: segments and export (row 15): `Segment`, `segments`, `verify_segment`, JSONL `to_jsonl`/`from_jsonl`, `SqliteTrail::export_segment`; a segment verifies alone and chains to the one before it. No pruning. `verify` now delegates to `verify_segment`. Lock only: `cargo update` (10 packages, SUP-015).
- Added: signed checkpoints (`Checkpoint`, `CheckpointSigner`; Ed25519 via `ed25519-dalek` 3.0.0): `verify_trail` detects records removed from the end (T3) and a trail rewritten from a checkpointed point (T4, while the attacker lacks the key). `Error` gains `BadSignature`, `Truncated`, `CheckpointMismatch` (Breaking for exhaustive matches, pre-release). `SigningKey`/`VerifyingKey` re-exported. CI `portfolio.yml` pin moved to coderipper dc45e36.

## 0.1.1 - 2026-11-24 (allocated by pm-assist; postgres and mysql backends)

- Added: `SqliteTrail::open_backend(id, endpoint, namespace)` opens a trail on any PersistAnt kv backend; cargo features `postgres` and `mysql` enable the server backends (PersistAnt's matrix covers postgres 16.15, mysql 8.4.11); `Endpoint` is re-exported. A namespace prefixes keys so trails can share a database (default none: existing keys unchanged). CI runs the store checks against both servers.

## 0.1.0 (breaking format polish; allocated by pm-assist 2026-11-23)

- **Breaking (record format, pre-release, no stored trail yet):** `key_id` is now a hashed record field (`Record::key_id`, `Event::key_id`), no longer inside the body (`typed_event` sets it from the context); `Event` gains a field. `next_record` and `verify` now refuse a `time` that is not UTC RFC 3339 (`...Z`; `Error::BadTime`) and a `seq` above 2^53 - 1, where canonical JSON numbers stop being exact (`Error::SeqTooLarge`). A `None` key_id is omitted from the stored record. Board-464 one-hash rule unchanged (guard test passes).
- Lock only: `url` 2.5.9 (pm-ants TASK).

## 0.0.5 - 2026-11-21

- Added: `typed_event`, building an `Event` from a `#[derive(Redact)]` value (redactant 0.1.14): the body holds each field's disposition (redacted, fingerprint tag, or kept value), never a withheld value; the derive's schema string becomes the record's `schema`. Allocated by pm-assist.

## 0.0.4 - 2026-11-20

- Added: slice 1 of the audit trail: one-hash BLAKE3 chain over RFC 8785 canonical JSON (`Record`, `next_record`, `verify`, `MemTrail`) and a SQLite-backed `SqliteTrail` on PersistAnt with a single-writer head compare-and-swap and crash recovery.
- Docs: internal review notes (kept privately).

## 0.0.3 - 2026-11-19

- Docs: ROADMAP row 11 records that PersistAnt's typed CAS and fencing token landed on its main (unreleased).

## 0.0.2 - 2026-11-16

- Updates `docs/DESIGN.md` for CireSnave's board-456 rulings (D1 canonical JSON, D2 single-writer guard from the start, D3 BLAKE3, D4 real PersistAnt backend in slice 1): section 4b is the BLAKE3 crate review, sections 5 and 5b the storage needs and what PersistAnt `origin/main` `a2415d7` has and lacks (compare-and-swap and lease are certified on SQL-backed key-value stores only, not plain files), section 11 the decisions. Verified by reading PersistAnt's `matrix/*.tsv` and `crates/persistant-kv/src/lease.rs`, and crates.io, GitHub and RustSec on 2026-11-16; unread claims stay marked UNVERIFIED.
- Adds `ROADMAP.md`: rows for the design's slices with status and blockers, and a table of each README headline claim with the command that backs it (one claim found stale: the README still says version 0.0.0). Verified against crates.io, the branch-protection API and PersistAnt's matrices on 2026-11-16.

## 0.0.1 - 2026-11-16

- Design note (no code): `docs/DESIGN.md`, the first AuditAnt design for review (board 423 ruled A: design first, nothing built). Event model, hash-chained trail and its claims, storage through PersistAnt, API sketch, smallest first slice and four decisions wanted.
