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
- Action: the README gains a runnable (doctested) SQLite and checkpoint snippet that states each of these. Limit: one agent, Windows only, SQLite only (not postgres, mysql or mariadb).
