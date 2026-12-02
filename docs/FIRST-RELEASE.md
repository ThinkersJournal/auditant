# First-release readiness checklist (a check, not a publish)

Asked by pm-ants 2026-12-02 (PM GO). **auditant stays unpublished** (`publish = false`; crates.io holds only the 0.0.0 placeholder). Measured on branch `lane-first-release` off `origin/main` 3d894fe, rustc 1.100.1, Windows 11. Items marked FIXED are fixed on that branch only.

| # | Item | Verdict |
|---|---|---|
| 1 | README example compiled in CI | **PASS.** `src/lib.rs` has `#[doc = include_str!("../README.md")]`, so `cargo test` (CI `test`, 3 OSes) compiles and runs the README snippet as a doctest (the doctest passed locally: 1 passed). |
| 2 | Fresh-eyes trial (6.24) | **PASS**, `docs/FRESH-EYES-TRIAL.md`. README text improved from its findings (FIXED). |
| 3 | MSRV stated and tested | **FIXED.** `rust-version = "1.94"`; new CI job `msrv (1.94)` runs `cargo check --locked --all-targets --all-features`; same command passed locally on `cargo +1.94`. Not yet a required check on `main`. |
| 4 | Licence files | **PASS** for `LICENSE-MIT` and `LICENSE-APACHE` at root (single crate); `license = "MIT OR Apache-2.0"`. **GAP (call):** no `NOTICE` file exists; the crate ships no third-party bytes (all deps via cargo), so none is required. MIT holder `Eric Evans` is CireSnave's call (ROADMAP row 18). |
| 5 | Metadata | **FIXED.** `readme`, `repository`, `license` were set; added `keywords`, `categories`, and a real `description` (the old one said "Planned... no API yet"). `exclude` added so HANDOFF.md, `.github/`, `.coderipper.toml`, `.gitattributes` are not packaged (`cargo package --list` shows none). Still unset: `homepage`, `documentation` (defaults apply). |
| 6 | No path or git deps | **PASS.** `cargo metadata --no-deps` lists 9 deps, all `registry+crates.io`, none with a path; `cargo tree -e normal` finds 0 path/git sources; `deny.toml` `[sources]` denies git. |
| 7 | Latest version per dependency | **FIXED.** `cargo update --dry-run` listed 14 drifts; applied (`Cargo.lock`), `redactant` requirement raised 0.1.14 to 0.1.17. Direct deps are on latest at the lock. Tests, clippy `-D warnings`, `cargo deny check` green locally (advisories, bans, licenses, sources ok). The chrono ignore (row 17) is still in force, expires 2026-12-17. |
| 8 | Yank policy | Proposed, for the PM to confirm: yank only a version that verifies a tampered trail as intact, stores a secret, or breaks the on-disk format without a Breaking bump; otherwise fix forward. A chain-format change is always Breaking. |

## Before the publish (PM)

- **HELD** (CireSnave, board 534 answer B, as relayed by pm-ants 2026-12-02): see ROADMAP row 20.
- Correction: the SQLite trail is not Linux only (`cargo test --test store`, 5 passed on Windows 2026-12-02; no platform `cfg` in `src/`). The trial transcript's "Linux only" line records the README as it then was.
- `publish = false` stays until the PM lifts it. The README still says "Pre-release, unpublished" and the placeholder text; edit that at publish.
- Version number is the PM's (this PR does not bump).
- The backends CI job (postgres/mysql) was not run locally in this pass.
- Not re-run: a second trial of the edited README.
