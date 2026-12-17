# Mutation record

Measured 2026-12-17 at main e2f602e (0.4.2) with `cargo-mutants 27.1.0`, default features, command:
`cargo mutants --file src/chain.rs --file src/checkpoint.rs --file src/export.rs --file src/typed.rs --file src/store.rs -j 2 --timeout-multiplier 4`.
Server backends were not exercised (`tests/backends.rs` skips without URLs), so the `postgres` and `mysql` paths are outside this run; `src/lib.rs` has no mutable logic.

**188 mutants: 153 caught, 12 missed, 21 unviable (did not compile), 2 timeouts.** Caught = a test failed; unviable are not counted against the tests. A timeout is a hang, which a test run notices as a failure, but it is not a named assertion.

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

## Timeouts (2)

`src/store.rs:280` and `:291`: `+= 1` to `*= 1` in the read loops of `verify_against` and `verify_all` (the sequence number stops advancing at 0, so the loop never ends).

## Reading it

- The chain hash, the canonical-JSON step, signature checking and the single-writer conflict path are among the 153 caught; the table above is the gap, not a guarantee about anything outside the run.
- The typed arms and `unhex` and `recover` are the ones that touch stored data or recovery, so they come first; the Display and Debug mutants are cosmetic.
