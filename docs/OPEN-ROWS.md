# Rows that open when a consumer asks (rule 6.31)

Written 2026-12-18 at main 54c2b36 (0.4.5), persistant 0.30.2. Nobody has asked for either row, so neither ships public API. Each has a smallest tested slice already in the tree, and exact prerequisites.

## ROADMAP row 11: the fencing token

**What it buys.** The head already moves by compare-and-swap on the expected head, so two writers cannot both win. A fencing token adds one thing: a writer that lost its lease (paused, partitioned) and still holds a matching expected head is refused. That only matters when a writer holds a lease, which is a multi-process deployment; `SqliteTrail` takes no lease today.

**Prerequisites (all of them):**
1. A consumer that runs more than one writer process against one trail and asks for lease-fenced writes.
2. A backend with `lock.fencing` (PersistAnt 0.27 and later: SQLite, PostgreSQL, MySQL and MariaDB; refused on a blob store).
3. A stored-head change: `Head` gains an `epoch` (serde default 0, so an existing trail reads as epoch 0), and `advance_head` takes the writer's token. That alters the stored head format: additive for readers, and it needs a versioned note in UPGRADING.
4. Not `update_record`: it retries a lost race by re-running the closure, and the head guard must fail instead (assessed 2026-11-19, unchanged).

**Smallest tested slice, shipped as test-only code:** `src/fence.rs` (`#[cfg(test)]`, nothing public) fixes the rule (`admit(head_epoch, token)`: refuse `token < epoch`, else the epoch becomes `token`) and tests it against a fake lease, with a known-bad control (a head that ignores tokens admits the stale holder). It does not show any interaction with PersistAnt's real `Lease`, or a concurrent test; those need prerequisites 1 to 3.

## ROADMAP row 12: the plain-file trail

**Blocker.** The single-writer guard needs `kv.compare_and_swap`; PersistAnt's plain-file store (`fs`) is a blob store and refuses it. Owner: the persistant lane (blob compare-and-swap). No [ASK] sent, because no consumer has asked.

**Prerequisites:**
1. A consumer that wants a plain-file (non-SQL) trail. secretant-mcp uses SQLite through persistant and has not asked (pm-ants, 2026-12-17).
2. A PersistAnt release in which `fs` offers `kv.compare_and_swap` (or a blob CAS that the key-value layer over blobs can use). Then `SqliteTrail::open_backend("fs", ...)` is the first thing to try, with the durability class `fs` declares checked against the `Process` the store asks for.
3. A decision about crash-orphan recovery on a file store (the orphan record written before the head moves is adopted by `recover`).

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

## Mutation testing of the test-only code

`cargo mutants` sees 0 mutants in files compiled only under `cfg(test)`, so `src/plain.rs` and `src/fence.rs` are also compiled when the private feature `__plain` is on (not part of the API; dead code is allowed in that build). `cargo mutants --features __plain -j 1 --timeout-multiplier 4 --file src/plain.rs --file src/fence.rs` (2026-12-18, 0.4.7 plus the open-during-append fix, shared target dir `C:/cb/<n>`): **20 mutants: 12 caught, 6 unviable, 2 timeouts, 0 missed.** The two timeouts are hangs, not assertions: `key` returning a constant string, and `head_seq` returning `Ok(None)` (each makes the append loop in the two-process test spin on lost races). A timeout is not counted as caught. `src/fence.rs` produced no mutants of its own beyond those in these files' counts (its `admit` is exercised by its tests; the run lists what it generated in the cargo-mutants output, not repeated here).
