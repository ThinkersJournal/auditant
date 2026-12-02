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

Limit: the agent saw the pre-edit README; the edited README has not been re-run through a second trial. The trial ran on Windows only. It exercised `MemTrail` only, not the SQLite trail.
