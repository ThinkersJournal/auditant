# Upgrading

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
