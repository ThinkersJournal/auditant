# Fresh-eyes trial (EXPECTATIONS 6.24), 2026-12-02

Agent: Sonnet sub-agent (model pinned, not Opus), given ONLY the README as it was at `origin/main` 3d894fe (copy of that README), told not to read any other repo file. The crate is unpublished, so it was handed the path dependency `auditant = { path = ... }`; every other fact came from the README. Result: **PASS**, first compile, both assertions held, no code changes.

## Transcript (agent's report, verbatim in substance; compiler output trimmed by the agent)

1. `cargo new app --vcs none` (cargo 1.100.1).
2. `cargo add serde_json` (1.0.154). A guess: the README never names the dependency.
3. Appended the path dependency to `Cargo.toml`; wrote `src/main.rs` = the README snippet inside `fn main()` plus a `println!` after each step.
4. `cargo run`: compiled auditant 0.1.4 and its dependencies (persistant, blake3, sqlx, opendal, ...) in about 1 minute, no errors or warnings in the last 30 lines read. Output:
   ```
   step 1: emitted 1 record
   step 2: verify OK on untouched trail
   step 3: verify failed after edit (tamper detected)
   ```

## Where the README fell short (agent's list) and what changed

| Gap the agent named | Action |
|---|---|
| `serde_json` dependency, no Cargo.toml/install line | README now names both dependencies |
| Snippet is not a program (no `fn main`) | README says to put it in `fn main()` |
| `emit` needs no trait import; `verify` error type; `records` is public (for tamper tests) | README states each |
| MSRV / edition not stated | README states 1.94, edition 2024 |
| Heavy dependency tree / slow first build | README says so |
| "Linux only" vs. ran on Windows | README says `MemTrail` is cross-platform, only the SQLite trail is Linux only |
| `schema`/`key_id` meaning, how to read the failing index | NOT changed: the types are documented in rustdoc; left to a later pass |
| Path dependency (crate unpublished) | N/A until the publish |

Limit (trial 1): the agent saw the pre-edit README. The trial ran on Windows only. It exercised `MemTrail` only, not the SQLite trail.

# Trial 2 (2026-12-02), on the EDITED README

Agent: Sonnet sub-agent (model pinned, not Opus), given ONLY the README as on `lane-first-release` head fbe038d (the edited text), plus the path dependency to this worktree (the crate is unpublished). Told to read no other crate file. Result: **PASS**, first real compile, both assertions held, example logic unchanged.

## Transcript (agent's report, verbatim in substance)

1. Read the README.
2. `cargo new app --vcs none`.
3. `cargo add auditant --path <worktree>` (wrote a long relative path and `version = "0.1.4"`), then `cargo add serde_json`; read `Cargo.toml`.
4. `cargo run` printed "Hello, world!": the agent's first write to `main.rs` failed on a harness read-first rule (its tool slip, not the README). That run also warned `unused dependency 'auditant'`, an artifact of the placeholder `main.rs`.
5. Wrote the example inside `fn main()` plus a `println!` per step; `cargo run`: about 47 s, about 240 crates, no errors or warnings. Output:
   ```
   step 1: emitted one event; trail has 1 record(s)
   step 2: first verify OK
   step 3: tamper detected: HashMismatch { seq: 0 }
   ```

## Remaining gaps (agent's list)

- No dependency lines given; `cargo add` filled the gap, so none needed.
- Does not say how to check the 1.94 MSRV (cargo reported 1.100.1 compatible).
- `verify`'s error type and variants (`HashMismatch { seq }`) are not named in the README; "names the failing record" held. Not changed: in rustdoc.
- `Event` constructor/exhaustiveness not stated; the struct literal worked.
- The previous trial's gaps (serde_json, `fn main`, MSRV, slow build, platform) were not raised again.

Limit: one agent, Windows only, `MemTrail` only (not the SQLite trail). No README change was made from this trial.

— lane: auditant

# Trial 3 (2026-12-17), README at 0.4.1 (cd0532c), now including storage and checkpoints

Agent: Sonnet sub-agent (model pinned), given ONLY the README plus a path dependency (told to read no other repo file; rustdoc allowed if the README fell short, each time noted). Windows. Result: **PASS for the in-memory and typed snippets, FAIL for storage and checkpoints** (first cold build 1m49s, no errors).

- Tasks 1 and 2 (first snippet, typed snippet): worked first time; password absent from the stored body.
- Task 3 (SQLite trail, signed checkpoint every 2 records, verify): the README named the calls but gave no signatures, so the agent built rustdoc (59 s) and read it; then it worked first compile.
- Gaps named: no code for storage/checkpoints; `SigningKey`/`VerifyingKey` re-export and `from_bytes(&[u8; 32])` / `.verifying_key()` not mentioned; `every` semantics (checkpoint when seq + 1 is a multiple of N, so N = 2 gives records 1 and 3; 0 refused; `time` is the caller's UTC RFC 3339); `open` takes `&Path`; `emit` on `SqliteTrail` takes `&self`; what `verify_against` returns (head hash); what `key_id: None` means.
- Action: the README gains a runnable (doctested) SQLite and checkpoint snippet that states each of these. Resolved: Trials 4 and 5 (from crates.io 0.4.8 and 0.5.0) passed every snippet; the README is `include_str!`-ed into the crate as doctests, so its snippets compile on every `cargo test --doc`. Limit: one agent, Windows only, SQLite only (not postgres, mysql or mariadb).

# Trial 4 (2026-12-18), from crates.io: auditant 0.4.8

Agent: Sonnet sub-agent (model pinned), a registry dependency `auditant = "0.4.8"` only (no path dependency), README read from the crates.io README API. Windows. `cargo tree` / `cargo metadata`: auditant 0.4.8 from `registry+https://github.com/rust-lang/crates.io-index`.

- **PASS for all four README snippets**: emit/tamper/verify (`HashMismatch { seq: 0 }`), typed event (password absent, `role` kept), SQLite trail with a signed checkpoint every 2 records (checkpoints returned at n=1 and n=3; `verify_against` returned the head hash), `DynamicEvent` (body identical to the typed one). Each compiled and ran first time.
- Gaps named: the SQLite snippet needs `tempfile` (not stated); `redactant` needs `--features derive` with no command given; snippets are bare statements (wrap in `fn main`); the second value of `emit_checkpointed` is not described; the sentence "`every` of 0 is refused" read as garbled (reworded); the README's `!contains("hunter2")` check in the dynamic snippet is trivially true because that value is never passed in.
- docs.rs: the 0.4.8 documentation build failed (docs.rs build 5929846, nightly 1.102.0-nightly 2026-12-17, `--all-features`); the errors are in dependencies (`opendal-core` 0.60.0 E0477, `persistant-kv` 0.30.20 E0311), not in auditant. docs.rs shows 0.3.1 as the last good build, so rustdoc for 0.4.8 is not available there.

Limit: one agent, Windows only, SQLite only. Readme text came from the registry, rustdoc was not used.

— lane: auditant


# Trial 5 (2026-12-20), from crates.io: auditant 0.5.0

Agent: Sonnet sub-agent (model pinned), a registry dependency `auditant = "0.5.0"` (Cargo.lock: `source = "registry+https://github.com/rust-lang/crates.io-index"`), README read from the unpacked registry crate. Windows.

- **PASS: all four README snippets and all five examples** compiled first time and ran (agent's report). I read the trial project's build log (0 `error` lines, `Finished`), the lock source line, and that five example executables exist; I did not re-run them.
- Gaps named (reading the README): stale "not on docs.rs" and "first release" lines; the dependency crates scattered through the prose, no `redactant` version; `cargo run --example` works only from a checkout or the unpacked source; "records 1 and 3" next to a 0-based loop. Fixed in the README on 2026-12-20 (docs.rs line, one dependency sentence, the examples sentence, "the records with `seq` 1 and 3"). Not changed: the "Known users" lines (they state which published versions are used).

Limit: one agent, Windows only, SQLite only; the first build waited about 6,900 s for a build slot because of a wrong flag, which is a process cost, not a README finding.

— lane: auditant

# Trial 6 (2026-12-21), the fenced-token docs on `lane-stale-token`

Two Sonnet sub-agents (model pinned), each given ONLY README.md and docs/UPGRADING.md of a `git archive` of the branch plus a path dependency, no other crate file, tasks: a retry loop that handles `Error::StaleToken { seq, token, epoch }` and a lost race, a correct `emit_checkpointed_fenced` call, and a `match` on `Error`. Windows.

- Read 1 (7dc6b59's parent, 2b28a4e): compiled and ran first time. Gaps named and fixed in the README: where `Error` is imported from, what token to take without a lease, the argument types of `emit_checkpointed_fenced`, and the fenced call being findable from the checkpoint paragraph.
- Read 2 (7dc6b59): compiled and ran first time (exit 0, all asserts held: stale token refused with the three values, a new token `epoch + 1` appended, two checkpoints signed, a stale checkpointed append refused and signed nothing). Remaining guesses were types the compiler confirmed (`head()` returns `Result<Option<Head>>`, `seq` and `epoch` are `u64`, `Error` has `Display`); none was about behaviour. The `Conflict` arm was not exercised (it needs a second writer).
- Limit: Windows, SQLite only, one agent per read, plain-number tokens (no PersistAnt lease).

# Trial 7 (2026-12-21), two racing writers (same branch, README + UPGRADING only)

One Sonnet sub-agent (model pinned): three threads, each with its own `SqliteTrail::open` of one file; two writers share token 2 and must store 15 events each despite lost races, one holds token 1 and must stop at once; a lost race is retried, a refused token stops that writer. Windows.

- Result: compiled after one rustdoc lookup; 3 runs exited 0 (lost races per writer 0 to 9, the stale writer stored 0, head seq 30, chain verifies, 31 records).
- Behaviour guesses: none (`Conflict` retried with the same token, `StaleToken` stops, as the README says). Gaps named and fixed in the README (a54a955): the README never mentioned `verify_all` (the agent guessed a `records()` method that does not exist and read rustdoc to find it), the `Head` field types, and how to put a trail at epoch N without a lease (one `emit_fenced(event, N)`).
- Limit: threads in one process on Windows, SQLite only, one agent; the fixed text has not had a third read.

Trial 7, third read (README at the fixes of a54a955): compiled first time, no rustdoc, 3 runs exit 0 (lost races 10, 21 and 7; head seq 30, epoch 2, 31 records, `verify_all` matched the head). Remaining guesses were small and are now in the README: that `emit_fenced` reads the head itself and can be retried in a plain loop after a `Conflict`, and that setting an epoch with `emit_fenced` stores a record. Not stated and not changed: whether `SqliteTrail` is `Send`/`Sync` (the task opens one per thread).

# Trial 12 (2026-12-28), fencing again, from README.md only (daa157c, 0.8.1)

One Sonnet sub-agent (model pinned), a path dependency on a `git archive` of daa157c, only README.md to read. Tasks as in trial 6. Windows.

- Result: compiled first time, no rustdoc; 3 runs exit 0 (the sub-agent's report; I did not re-run them).
- Gaps named and fixed in the README: `Event` is `Clone` (needed to retry), `Record`'s traits, `BadSignature` is a unit variant, the checkpoint covers the appended record, what a retry of `emit_checkpointed_fenced` does, writers that each use `epoch + 1` supersede each other, and the `Error` sentence reworded. The retry and supersede sentences come from reading `src/store.rs`, not from a run.
- Limit: one agent, SQLite only, plain-number tokens; the fixed text has not had a second read.
