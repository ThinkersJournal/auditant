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
