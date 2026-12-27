# Mutation record

Measured 2026-12-17 at main e2f602e (0.4.2) with `cargo-mutants 27.1.0`, default features, command:
`cargo mutants --file src/chain.rs --file src/checkpoint.rs --file src/export.rs --file src/typed.rs --file src/store.rs -j 1 --timeout-multiplier 4`, run under `tools/build-slot.py`.
**Jobs and target dir:** `--jobs 1`. The build and test output of this run (baseline log) is under a shared target directory `C:/cb/<n>` (`CARGO_TARGET_DIR` is not set in the shell; the directory comes from the build environment), shared with other builds on this machine. A first run at `--jobs 2` on the same shared target gave different numbers (below); only the `--jobs 1` numbers are claimed.
Server backends were not exercised (`tests/backends.rs` skips without URLs), so the `postgres` and `mysql` paths are outside this run; `src/lib.rs` has no mutable logic.

**188 mutants: 152 caught, 12 missed, 21 unviable (did not compile), 3 timeouts** (43 min). Caught = a test failed; unviable are not counted against the tests. A timeout is a hang, which a test run notices as a failure, but it is not a named assertion.

## Missed (12): the tests would not notice these changes

Not triaged for equivalence yet: a missed mutant is either a missing test or a change with no observable effect, and this record does not say which. They are listed so the next pass starts from names.

| Where | Mutation |
|---|---|
| `src/chain.rs:76` | `Display for Error::fmt` returns `Ok(Default::default())` (message text unasserted) |
| `src/chain.rs:229` | `>` to `==` and to `>=` in `verify_segment` (two mutants) |
| `src/checkpoint.rs:59` | `\|\|` to `&&` in `unhex` |
| `src/export.rs:57`, `:62` | `&&` to `\|\|` in `Segment::follows` and `Segment::starts_trail` |
| `src/store.rs:39` | `Debug for SqliteTrail::fmt` returns an empty result |
| `src/store.rs:81` | `head_key` returns `""` or `"xyzzy"` (two mutants) |
| `src/store.rs:183` | `\|\|` to `&&` in `SqliteTrail::recover` |
| `src/typed.rs:31`, `:32` | match arms `Disposition::Redacted` and `Disposition::Fingerprint` deleted in `Collect::field` |

## Timeouts (3)

`src/chain.rs:182`: `delete !` in `next_record` (`!valid_time(&ev.time)` becomes `valid_time(&ev.time)`). The `--jobs 2` run called this one caught; at `--jobs 1` it timed out, so it is recorded here, not as caught.

`src/store.rs:280` and `:291`: `+= 1` to `*= 1` in the read loops of `verify_against` and `verify_all` (the sequence number stops advancing at 0, so the loop never ends).

## Reading it

- 152 of the 188 are caught by an assertion; the table above and the timeouts are the gap. I did not check which area each caught mutant sits in, so this record says nothing about the chain hash, signature checking or the writer-conflict path beyond that count.
- The typed arms and `unhex` and `recover` are the ones that touch stored data or recovery, so they come first; the Display and Debug mutants are cosmetic.

## Corrections: the first run (`--jobs 2`, same shared target dir)

That run reported 153 caught, 12 missed, 21 unviable, 2 timeouts. Against the `--jobs 1` run: the 12 missed mutants are the same 12 (identical list); the two `store.rs` timeouts are the same; one mutant differs, `src/chain.rs:182` (`delete !` in `next_record`), caught at `--jobs 2` and a timeout at `--jobs 1`. So one "caught" overstated (153 became 152 and 2 timeouts became 3). The cause was not investigated; the lesson is to run `--jobs 1`, and to read a timeout as "not caught by an assertion".

## Row 21 triage (2026-12-17, `tests/mutant_triage.rs`, `--jobs 1`, shared target dir `C:/cb/<n>`)

Nine tests were added, one or more per missed mutant. A second `--jobs 1` run over the mutants of the affected functions (filters on `Display for Error`, `verify_segment`, `unhex`, `Segment::follows`, `Segment::starts_trail`, `Debug for SqliteTrail`, `head_key`, `SqliteTrail::recover`, `Collect`, `next_record`, `verify_against`, `verify_all`; 65 mutants, 61 caught, 1 unviable, 2 timeouts, 1 missed) gives:

| Mutant | Now | By |
|---|---|---|
| `Display for Error::fmt` empty | caught | `error_display_says_which_record_and_what` |
| `verify_segment` `>` to `==` and to `>=` (seq limit) | caught | `verify_segment_accepts_seq_at_the_limit_and_refuses_one_beyond` |
| `unhex` `\|\|` to `&&` | caught | `a_malformed_checkpoint_signature_is_refused_not_a_panic` (odd and multi-byte signatures must be `BadSignature`, not a panic) |
| `Segment::follows`, `starts_trail` `&&` to `\|\|` | caught | `segment_follows_needs_both_the_seq_and_the_link`, `segment_starts_trail_needs_both_seq_zero_and_genesis_prev` |
| `Debug for SqliteTrail` empty | caught | `sqlite_trail_debug_names_the_type` |
| `head_key` to `""` and to `"xyzzy"` | caught | `namespaces_in_one_database_keep_separate_heads` |
| `recover` `\|\|` to `&&` | caught | `an_orphan_with_a_valid_hash_but_the_wrong_link_is_refused_on_open` |
| `Collect::field` delete `Fingerprint` arm | caught | `a_fingerprint_field_with_a_key_is_stored_as_a_fingerprint` |
| `chain.rs:182` `delete !` in `next_record` | caught in this run (timeout in the first `--jobs 1` run, caught at `--jobs 2`) | existing tests; the earlier timeout was not reproduced, so it is noted as unstable, not explained |
| `Collect::field` delete `Redacted` arm | **still missed: equivalent** | the deleted arm is `Disposition::Redacted => json!({"d": "redacted"}),` (`src/typed.rs:31`) and the catch-all arm `_ => json!({"d": "redacted"}),` (`src/typed.rs:41`, "Disposition is non-exhaustive: an unknown one fails closed") produces the identical value, so deleting the explicit arm changes no output |
| `store.rs:280`, `:291` `+=` to `*=` | **still timeouts** | the loop counter stays 0 and never ends; seen only as a hang, not an assertion |

Not run again: the other 123 mutants of the first `--jobs 1` run are unchanged by these tests (new tests only add checks). The totals after this row are therefore not a fresh full run; a full rerun would give them.

## `src/dynamic.rs` (2026-12-18, main 54c2b36, 0.4.5, `--jobs 1`, shared target dir `C:/cb/<n>`)

`cargo mutants -j 1 --timeout-multiplier 4 --file src/dynamic.rs` (default features): **6 mutants: 2 caught, 0 missed, 4 unviable, 0 timeouts.** The file has little arithmetic or branching to mutate, so the count is small; the unviable ones are whole-function replacements that do not compile. The tests that catch them are in `tests/dynamic.rs`. This does not show that the fail-closed paths (no key gives redacted; empty schema, empty path and repeated path are errors) are tested beyond what those tests assert.

## Full rerun, every file (2026-12-18, lane-msrv on main 41bef8e = 0.4.9, `--jobs 1`, own target dir `C:/Projects/auditant-mut-target`, Windows)

`cargo mutants --jobs 1 --all-features` (the private `__plain` feature included, so `src/plain.rs` and `src/fence.rs` are mutated too): **222 mutants tested in 2 h: 184 caught, 1 missed, 32 unviable, 5 timeouts.** A timeout is not counted as caught.

- **Missed (1): equivalent.** `src/typed.rs:31` delete match arm `Disposition::Redacted` in `Collect::field`: the catch-all arm `_ => json!({"d": "redacted"})` returns the identical value, so no test can tell them apart. Same as the earlier row-21 finding.
- **Timeouts (5):** `src/chain.rs:176` `+` to `*` in `next_record`; `src/store.rs:297` and `:308` `+=` to `*=` in `verify_against` and `verify_all`; `src/plain.rs:16` `key` to `"xyzzy"` and `:44` `head_seq` to `Ok(None)`. Each is seen only as a hang, not as a failed assertion.
- Not run: postgres and mysql backends (`tests/backends.rs` needs the service containers); Linux and macOS; `--features postgres,mysql` code paths.


## `src/store.rs` after the fencing change, full suite and servers (2026-12-20, main 9f806c6 = 0.5.0, `--jobs 1`, own target dir `C:/Projects/auditant-mut-target`, Windows)

Command: `cargo mutants --jobs 1 --all-features -f src/store.rs` with `AUDITANT_PG_URL`, `AUDITANT_MYSQL_URL`, `AUDITANT_MARIADB_URL` set to my own PostgreSQL 16.15, MySQL 8.4.11 and MariaDB 11.4 containers and `AUDITANT_REQUIRE_BACKENDS=1`, so the `backends` test ran for every mutant. Baseline (unmutated): 86 s build, 41 s test; cargo-mutants set the test timeout to 208 s.

**Result: 68 mutants tested in 42 min: 50 caught, 1 missed, 15 unviable, 2 timeouts.**
- **Missed (1):** `store.rs:165` delete `!` in `emit_after_fenced`. A real gap: a different event over a record already stored at that sequence number, with the head not yet moved, was untested. Test added (`a_different_event_over_a_stored_record_conflicts_and_leaves_the_head`); the rerun of that one mutant is recorded below.
- **Timeouts (2), `verify_against` (`store.rs:339`) and `verify_all` (`store.rs:350`), each `+=` to `*=`:** the loop counter stops advancing, so the run hangs. The unmutated baseline finishes in 127 s (86 s build + 41 s test), so it does not hang; the 208 s limit is reached only with the mutation. Each is therefore a detected change (a hang), listed here separately and NOT in the 50 caught.

An earlier run of the same file with only `--test backends` (59 mutants: 14 caught, 31 missed, 13 unviable, 1 timeout) is an upper bound, not a result: it never ran the other test files, so its 31 missed are not gaps.

Not run: Linux and macOS. `src/fence.rs` after the change: see its section below (5 of 5 caught).

**Rerun of the one miss (2026-12-20, same command with `-F "delete ! in SqliteTrail::emit_after_fenced"`, baseline 104 s build + 50 s test, timeout 253 s): 1 mutant tested, 1 caught** (`store.rs:165:12`), by the new test. The other 67 mutants were not rerun.

## `src/fence.rs` (2026-12-21, tree of main cc523fc = 0.6.0, `--jobs 1`, own target dir `C:/Projects/auditant-mut-target`, Windows)

`cargo mutants --jobs 1 --all-features -f src/fence.rs` (baseline 72 s build + 45 s test, timeout 230 s): **5 mutants tested: 5 caught, 0 missed, 0 unviable, 0 timeouts.** Not run: Linux and macOS, the server backends (this file takes no server).

## `src/plain.rs` (2026-12-22, source of main cc523fc = 0.6.0, `--jobs 1`, `--all-features`, own target dir, Windows)

`cargo mutants --jobs 1 --all-features -f src/plain.rs` (baseline 175 s build + 84 s test, timeout 422 s): **15 mutants tested: 7 caught, 0 missed, 6 unviable, 2 timeouts.** The two timeouts are **timeout, unconfirmed**: not counted as caught, and not rerun with a longer limit. `src/plain.rs:16:5` `key` returning `"xyzzy"` and `src/plain.rs:44:9` `head_seq` returning `Ok(None)`. By reading, each hangs the test's writer loop: with one constant key every create after the first is refused, and with a head that is always `None` every append wants sequence number 0, so the loop retries `Conflict` forever and never reaches its 40 wins. The same two timed out in the 2026-12-18 run. Not run: Linux and macOS.

## `src/checkpoint.rs` (2026-12-22, tree of main cc523fc = 0.6.0, `--jobs 1`, `--all-features`, own target dir, Windows)

`cargo mutants --jobs 1 --all-features -f src/checkpoint.rs` after the hex-digit change (baseline 86 s build + 49 s test, timeout 250 s): **25 mutants tested: 24 caught, 0 missed, 1 unviable (`Checkpoint::sign` returning `Ok(Default::default())`), 0 timeouts.** Not run: Linux and macOS.

## `src/store.rs`, the refused-token error and the fenced checkpointed append (2026-12-22, `--jobs 1`, `--all-features`, own target dir, Windows)

`cargo mutants --jobs 1 --all-features -f src/store.rs --re 'emit_after_fenced|advance_head|emit_checkpointed|checkpoint_after|stale|emit_fenced'` on the branch that adds `Error::StaleToken` and `emit_checkpointed_fenced` (baseline 79 s build + 83 s test, timeout 418 s): **20 mutants tested: 11 caught, 0 missed, 9 unviable, 0 timeouts.** The unviable ones return `Default::default()` for a type that has no default (`stale`, `emit_fenced`, `emit_after_fenced`, `emit_checkpointed`, `emit_checkpointed_fenced`, `checkpoint_after`). The filter selects only the changed functions; the rest of the file keeps its 0.5.0 record. Not run: Linux and macOS.

## `src/plain.rs`, the cached head hint and the checkpoint rows (2026-12-25, source of this branch at f68f548, `--jobs 1`, `--features __plain`, own target dir, Windows)

`cargo mutants --jobs 1 --features __plain -f src/plain.rs` (listed 31; baseline 74 s build + 90 s test, timeout 454 s): **31 mutants tested in 46 min: 20 caught, 0 missed, 8 unviable, 3 timeouts** (20 + 0 + 8 + 3 = 31). The three timeouts are **timeout, unconfirmed**: not counted as caught, and not rerun with a longer limit. `src/plain.rs:17:5` `key` returning `"xyzzy"`, `src/plain.rs:64:9` `highest_under` returning `Ok(None)` and `src/plain.rs:88:9` `head_seq` returning `Ok(None)`. By reading, each hangs the test's writer loop as before: one constant key refuses every create after the first, and a head that is always `None` makes every append want sequence number 0, so the loop retries `Conflict` and never reaches its 40 wins. Before the run, nine hand-made breaks of the checkpoint rows each failed the named test written for it, and the unmodified copy passed all 20 plain tests. Not run: Linux and macOS.

## `src/store.rs`, `verify_all` against the stored head (2026-12-27, source of this branch at c441e09, `--jobs 1`, own target dir, Windows)

`cargo mutants --jobs 1 -f src/store.rs --re 'verify_all' --timeout 60 -- --test verify_head` (listed 8; baseline 120 s build + 4 s test; only `tests/verify_head.rs` ran against each mutant): **8 mutants tested in 7 min: 7 caught, 0 missed, 0 unviable, 1 timeout** (7 + 0 + 0 + 1 = 8). The timeout is `+=` replaced with `*=` in the read loop (`seq` stays 0, so the loop reads record 0 forever): **timeout, unconfirmed** by the tool, because the 60 s limit is 15 times the 4 s baseline and I did not rerun with a longer limit; by reading, the loop never ends. It is not counted as caught. The `r.hash != h.hash` mutants (`true`, `false`, `==`) are caught by the replaced-tail test and the intact-trail tests. Not run: the other test files against these mutants, Linux and macOS.
