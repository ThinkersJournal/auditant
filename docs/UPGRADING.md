# Upgrading

## 0.6.x to the next minor

- `Error` is `#[non_exhaustive]`: a `match` on it needs a `_` arm.
- A fencing token below the trail's stored epoch is `Error::StaleToken { seq, token, epoch }`, not `Conflict`. Match `StaleToken` to take the lease again; `Conflict` now means a lost race only (read the head and retry). `emit` and `emit_after` on a trail that has had a fenced append return `StaleToken { token: 0, .. }`.
- `emit_checkpointed_fenced` is the fenced counterpart of `emit_checkpointed`.

## 0.4.x to 0.5.0

- Retry: `emit_after` with the same event after the same head returns the stored record; a different event for that sequence number conflicts. Two writers that submit byte-identical events after the same head are therefore indistinguishable and produce one record.
- `Head` has a new public field `epoch`. Add `epoch: 0` wherever you build a `Head` with a struct literal. Heads already stored read as epoch 0 and are written back with the same bytes, so existing trails open, verify and take appends unchanged.
- `emit_fenced` and `emit_after_fenced` append under a fencing token. A trail that has had a fenced append refuses `emit` and `emit_after` (token 0) with `Conflict`; a version from before this change cannot append to such a trail (its head swap loses), and can still read and verify it. The stale-holder test uses two handles in one process, not two OS processes.

## 0.3.x to 0.4.0

- The minimum Rust version is 1.95 (was 1.94). Nothing in the API changed.
- `persistant` is 0.30.2. If you enable `postgres` or `mysql` here, you need no change: those features already turn on PersistAnt's matching `registry-*` feature.
- MariaDB: open it with the id `mariadb` (not `mysql`) through the `mysql` feature; PersistAnt 0.29.10 declares its `Process` durability.

## 0.2.x to 0.3.0

- A `postgres` or `mysql` URL that names no TLS mode now requires TLS. For a server without TLS add `?sslmode=disable` (MySQL `?ssl-mode=DISABLED`). `require` does not check the certificate.
- The re-exported `Endpoint` is the PersistAnt 0.28 type.
- SQLite trails written by 0.2.2 open, verify and accept appends unchanged.

## 0.1.x to 0.2.0

- A record body integer outside ±(2^53 − 1) is refused with `Error::UnsafeInteger`, on append and on verify. Store 64-bit ids as strings. 0.1.5 is yanked.
