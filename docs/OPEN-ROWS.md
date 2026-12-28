# Open rows 11 and 12: design notes (rule 6.31: demand orders the work, never whether)

Written 2026-12-18 at main 54c2b36 (0.4.5), persistant 0.30.2. Row 11 (the fencing token) is built as of 0.5.0 (see its note below). Row 12's public plain-file trail API is blocked on PersistAnt blob compare-and-swap; a test-only slice is in the tree. Each row lists its exact prerequisites.

## ROADMAP row 11: the fencing token

**What it buys.** The head already moves by compare-and-swap on the expected head, so two writers cannot both win. A fencing token adds one thing: a writer that lost its lease (paused, partitioned) and still holds a matching expected head is refused. That only matters when a writer holds a lease, which is a multi-process deployment; `SqliteTrail` takes no lease today.

**Prerequisites as written before it was built (no consumer was one of them; built under rule 6.31):**
1. A consumer that runs more than one writer process against one trail and asks for lease-fenced writes.
2. A backend with `lock.fencing` (PersistAnt 0.27 and later: SQLite, PostgreSQL, MySQL and MariaDB; refused on a blob store).
3. A stored-head change: `Head` gains an `epoch` (serde default 0, so an existing trail reads as epoch 0), and `advance_head` takes the writer's token. That alters the stored head format: additive for readers, and it needs a versioned note in UPGRADING.
4. Not `update_record`: it retries a lost race by re-running the closure, and the head guard must fail instead (assessed 2026-11-19, unchanged).

**Smallest tested slice, shipped as test-only code:** `src/fence.rs` (`#[cfg(test)]`, nothing public) fixes the rule (`admit(head_epoch, token)`: refuse `token < epoch`, else the epoch becomes `token`) and tests it against a fake lease, with a known-bad control (a head that ignores tokens admits the stale holder). It does not show any interaction with PersistAnt's real `Lease`, or a concurrent test; those need prerequisites 1 to 3.

## Row 11, design note: how the fencing token lands (written 2026-12-19; built the same day on `lane-fence`, still no consumer)

**Consumer.** None has asked. It would be a deployment that runs more than one writer process on one trail and takes a PersistAnt lease per writer. secretant-mcp is the nearest candidate and uses one process today.

**The change, in four parts.**
1. `Head` gains `epoch: u64` with `#[serde(default)]`, so a head stored by an earlier version (`{"seq":..,"hash":..}`) reads as epoch 0.
2. `advance_head` takes the writer's token. The rule is `fence::admit`: refuse a token below the stored epoch; otherwise the new head carries `epoch = token`. A writer with no lease passes token 0, which is admitted only while the stored epoch is 0, so existing single-writer use is unchanged.
3. **The compare-and-swap compares bytes.** `advance_head` re-serializes the expected head to build the "old" value. If `epoch` always serialized, an old stored head would be rewritten as `{"seq":..,"hash":..,"epoch":0}`, no longer equal to what is stored, and every append on an existing trail would lose its compare-and-swap. Two safe ways: `#[serde(skip_serializing_if = "is_zero")]` so epoch 0 serializes exactly as before, or compare against the bytes just read instead of a re-serialization. The migration test must pin whichever is chosen.
4. As built, `SqliteTrail` does not take the lease: the caller holds a PersistAnt `Lease` and passes `lease.token()` to `emit_fenced` / `emit_after_fenced`. Losing the lease means the next append carries a stale token and gets `Conflict` once a later holder has written. A stale holder is refused only after the newer holder has written, because the epoch lives in the stored head.

**Compatibility.** A reader from before the change ignores an unknown `epoch` field (the head type does not deny unknown fields), so it still opens, verifies and reads a trail written after. An old writer appending to an epoch>0 trail re-serializes the head without `epoch`, which no longer matches the stored bytes, so it gets `Conflict` and writes nothing: it fails closed. Public API: `Head` is a public struct with public fields, so a new field breaks code that builds a `Head` with a struct literal; that makes it a 0.x minor change, allocated by the gate, and needs an UPGRADING entry.

**Tests that must exist before it ships.**
- Migration: a head written by the previous version (bytes literal) reads back as epoch 0, and an append on that trail succeeds (this catches the byte-comparison trap in part 3).
- Two-process stale holder: process A takes a lease and pauses, B takes a greater token and appends, A resumes with its old expected head and is refused; known-bad control: the same run with the token ignored lets A through.
- An old-writer simulation: a head with `epoch` present, then a write that re-serializes it without `epoch`, gets `Conflict`.
- Mutation run of the changed `advance_head` at `--jobs 1`, recorded in `docs/MUTATION-RECORD.md`.

**Still open.** Whether the token should also stamp each record (it need not: the head is the only guarded write), and whether a lease should be per trail or per process.

## Row 27, design note: a typed stale-token error and a fenced checkpointed append (written 2026-12-21, no code)

**Gap.** `emit_fenced` and `emit_after_fenced` refuse a stale token with `Error::Conflict { seq }`, the same value as a lost race, so a caller must read `head().epoch` to tell them apart (the README says how). `emit_checkpointed` appends with token 0 and is refused on a trail that has had a fenced append, so a fenced writer cannot sign checkpoints through it.

**Plan, one Breaking PR.**
1. `Error::StaleToken { seq, token, epoch }`: the sequence number the append wanted, the token presented and the stored epoch. It is returned where `fence::admit` refuses (`emit_after_fenced`'s pre-check and `advance_head`), so `emit` and `emit_after` on a fenced trail return `StaleToken { token: 0, .. }`. A lost race stays `Conflict`.
2. `emit_checkpointed_fenced(ev, every, time, signer, token)`: the same as `emit_checkpointed` with the append done by `emit_fenced`.
3. `#[non_exhaustive]` on `Error`, in the same release, so a later variant is not Breaking again.

**Version consequence.** `Error` is an exhaustive public enum today: a new variant breaks a consumer's exhaustive `match`, and `#[non_exhaustive]` breaks it once more for the same reason. Pre-1.0 that is a minor number (the gate allocates it). Code that matched `Conflict` to detect a stale token stops matching it; the UPGRADING entry says to match `StaleToken`.

**Tests, known-bad first.** A stale token returns `StaleToken` with the stored epoch and the presented token (fails today: it returns `Conflict`); a lost race with a current token still returns `Conflict`; `emit` on a fenced trail returns `StaleToken { token: 0, .. }`; `emit_checkpointed_fenced` signs a checkpoint at the interval and a stale token signs none; a mutation run of the changed `admit` call sites at `--jobs 1`.

**Argument against, for the PM.** None strong: the cost is one Breaking release; the README workaround (compare with `head().epoch`) is a read plus a compare, race-free for a token below the epoch because the epoch never goes down.

## Row 19, design note: pruning without weakening verification (written 2026-12-21, no code)

**Invariant.** After any prune, `verify_all` still proves every record that remains is intact and chained to what came before it, and a reader can tell a pruned trail from a truncated one. `verify_all` starts at genesis (`prev` of record 0 is `GENESIS`) and compares what it reads with the stored head, so deleting the oldest records makes it fail with `Corrupt` naming the missing record.

**Design.** Verification starts from a checkpoint-anchored point instead of genesis: a stored anchor (`seq`, `hash`) taken from a signed checkpoint (`Checkpoint`, already stored beside the trail) or from an exported segment whose header head and chain are verified (`Segment`, `verify_segment`). `verify_all` then checks records from the anchor's `seq + 1` forward, using the anchor's hash as the first `prev`, and checks the anchor itself against the signed checkpoint. Nothing is deleted before the segment covering the range is exported and verified, and before a signed checkpoint at the segment's last `seq` is stored.

**The attack it must refuse.** An attacker with write access to the store deletes recent records, or rewrites the oldest remaining ones, and records an anchor that matches the rewritten data. The anchor must therefore be a signed checkpoint (the signing key is not the store's), a `seq` that never moves backwards, and never past the highest signed checkpoint. A pruned trail whose anchor is unsigned or whose signature fails must fail verification, the same as `Truncated` does today.

**Build order.** (a) this note; (b) tests first, known-bad: prune then tamper with the first remaining record (must be detected), prune with an unsigned or older anchor (must be refused), prune beyond the last signed checkpoint (must be refused), a pruned trail still verifies after reopen and across the backends; (c) code: a delete API only after (b) exists.

**Open.** Where the anchor lives (a record in the store, or beside the trail), whether the prune call takes the checkpoint or finds the latest one, and the version consequence (a new public method on the store, new behaviour for `verify_all`: the gate decides whether that is Breaking).

**Closed (2026-12-26, built on `lane-prune`).** Where the anchor lives: beside the trail under its own key (`anchor`), written with `put_if_absent` the first time and `compare_and_swap` after. Whether prune takes the checkpoint: it takes it explicitly, and refuses one whose signature, chain or seq does not fit. Version consequence: additive methods (`prune`, `anchor`, `verify_anchored`) plus one new `Error` variant (`Pruned`, `Error` is `#[non_exhaustive]`); `verify_all` on a never-pruned trail is pinned to its earlier result by a golden head hash in `tests/prune.rs`. Known-bad cases are named tests in the same file: a wrong checkpoint, a checkpoint signed by another key, a checkpoint at or past the head, a missing anchor, an anchor with an edited hash, an anchor signed by another key, an older anchor put back, an edited first remaining record, and a record removed from the end.

## ROADMAP row 12: the plain-file trail

**Blocker.** The single-writer guard needs `kv.compare_and_swap`; PersistAnt's plain-file store (`fs`) is a blob store and refuses it. Owner: the persistant lane (blob compare-and-swap). No [ASK] sent, because no consumer has asked.

**Prerequisites:**
1. A PersistAnt release in which `fs` offers `kv.compare_and_swap` (or a blob CAS that the key-value layer over blobs can use). Then `SqliteTrail::open_backend("fs", ...)` is the first thing to try, with the durability class `fs` declares checked against the `Process` the store asks for.
2. A decision about crash-orphan recovery on a file store (the orphan record written before the head moves is adopted by `recover`).

**Smallest tested slice, shipped:** `tests/plain_files_blocker.rs`, an unblock detector: it passes while `fs` refuses `kv.compare_and_swap` (with controls: sqlite opens with CAS, `fs` opens with `kv.get` alone) and FAILS the first time a persistant bump lets `fs` offer it, with a message pointing here. So the dependency-bump PR that unblocks the row says so itself.

## Row 12, plain files: a design that needs no compare-and-swap (pm-ants 2026-12-18)

PersistAnt's blob stores offer `create_exclusive` (fail if the key exists) even though they offer no compare-and-swap. A plain-file trail can use that as its writer guard instead of the head:

- **Writer guard:** `emit` builds record `n` from the highest existing record and calls `create_exclusive("rec/<n zero-padded>")`. If the key exists, another writer got there first: `Error::Conflict { seq: n }`. Exactly one of two writers racing for seq `n` creates the file. No head key is needed to decide who wins.
- **The head is derived, not stored:** the head is the highest `rec/` key (a prefix list, then verify the chain from there). Without a stored head there is no crash orphan, and `recover` has nothing to adopt: a record either exists or does not. The cost is a listing per `head()`; a cached head can be added later because it is only a hint.
- **What this changes against the SQL trail:** `emit_after(expected_head, ..)` becomes "create `rec/<expected.seq + 1>`", which fails if anyone appended; the same `Conflict` as today. Namespacing is a directory prefix.
- **Open points to settle before building:** (a) a torn file: `create_exclusive` plus the store's durability class (`fs-durable` declares `Machine` for it; plain `fs` less) decides whether a half-written `rec/n` can exist, and `verify` would reject it as a hash mismatch rather than skip it; (b) a reader racing a writer sees a partial file unless the store makes the create atomic; (c) the checkpoint rows (`ck/<seq>`, write-once) already fit `create_exclusive`.

**Built 2026-12-18, test-only, no public API, nothing announced (built without a consumer, rule 6.31):**
- `tests/plain_files_create_exclusive.rs`: two OS processes race to `create_exclusive` the same 200 keys on `fs`; for every key exactly one wins (Windows, persistant 0.30.20: one process won 31, the other 169, no key twice, none missed; control in the test: a second create of one key is refused). Linux: first run is CI's `test (ubuntu-latest)` on the PR; not run locally.
- `src/plain.rs` (`#[cfg(test)]` only): `PlainTrail` with `open(dir)`, `head_seq` (highest `rec/` key), `record`, `emit_after`, `emit`, `verify_all` over the same `Record` type. Tests: emit/verify/reopen; a second writer from the same head gets `Conflict`; a record overwritten below the trail is `HashMismatch`; and two OS processes appending 40 records each (Windows: 80 wins, 70 lost races, no duplicate sequence number, exactly 0..79, `verify_all` passes).
- Not shown: Linux (CI), `fs-durable` or any power-cut property, a reader racing a writer on a half-written file (open point b above), head listing cost on a long trail (it lists every `rec/` key). Making it public needs a consumer and those answers.

**Open points measured 2026-12-21 (Windows, persistant 0.30.21, tests in `src/plain.rs`, test-only):**
- **(a) Torn file.** A half-written `rec/n` is `Error::Corrupt` to read, `verify_all` stops on it (not skipped), `head_seq` still counts it, and an append from that head is refused with `Corrupt`, so the chain cannot continue past it (`a_torn_record_file_is_corrupt_and_blocks_the_append_after_it`; control: restoring the bytes makes the trail whole). Durability class: plain `fs` is refused at the `Machine` class and opens at `Volatile`; `fs-durable` opens at `Machine` (`the_store_is_opened_at_volatile_durability_and_a_machine_class_is_refused_or_not`). So a public plain-file trail must open `fs-durable` for a power-cut claim and say `Volatile` for `fs`.
- **(b) Reader racing a writer.** One thread appended 150 records while another verified in a loop: 73 whole reads, 0 torn reads, 0 other errors (`a_reader_racing_a_writer_never_sees_a_wrong_chain`). On Windows no half-written file was observed by a reader; this does not prove the store makes the create atomic, and the test accepts a torn read only as `Corrupt`, never as a wrong chain.
- **(d) Head listing cost.** `head_seq` after 999, 1000, 1001, 2000 and 2001 records: 0.41 s, 0.41 s, 0.55 s, 1.06 s, 1.33 s, correct at every page boundary (`the_head_is_found_across_listing_page_boundaries`). Cost is linear in the records, about 0.5 s per 1000 here, so a cached head hint (design above) is needed before a long trail is usable; the hint must stay a hint (verify the record it names).
- **Built 2026-12-25 (test-only, `src/plain.rs`):** a cached head hint (appends after the first do not list the trail; a lost race clears the hint and lists again, `appends_after_the_first_do_not_list_the_trail_again` and `a_stale_hint_loses_no_record`), and checkpoint rows `ck/<seq>` written with `create_exclusive` (nine tests; the same row twice is accepted, a different one for that seq is `Conflict`). Mutation record: `docs/MUTATION-RECORD.md`.
- **Remaining before a public plain-file trail:** Linux (CI) for these, then a consumer and the answers above. None of it waits on another lane except the compare-and-swap route.

## Mutation testing of the test-only code

`cargo mutants` sees 0 mutants in files compiled only under `cfg(test)`, so `src/plain.rs` and `src/fence.rs` are also compiled when the private feature `__plain` is on (not part of the API; dead code is allowed in that build). `cargo mutants --features __plain -j 1 --timeout-multiplier 4 --file src/plain.rs --file src/fence.rs` (2026-12-18, 0.4.7 plus the open-during-append fix, shared target dir `C:/cb/<n>`): **20 mutants: 12 caught, 6 unviable, 2 timeouts, 0 missed.** The two timeouts are hangs, not assertions: `key` returning a constant string, and `head_seq` returning `Ok(None)` (each makes the append loop in the two-process test spin on lost races). A timeout is not counted as caught. `src/fence.rs` produced no mutants of its own beyond those in these files' counts (its `admit` is exercised by its tests; the run lists what it generated in the cargo-mutants output, not repeated here).
