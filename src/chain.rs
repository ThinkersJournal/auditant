// SPDX-License-Identifier: MIT OR Apache-2.0

//! The chain core: records, hashing, `verify`, and the in-memory trail. No I/O.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Hash algorithm id stored per record, so the algorithm can change without breaking old trails.
pub const ALG_BLAKE3_V1: &str = "blake3-derive-key-v1";
/// The BLAKE3 `derive_key` context string; it is part of the format.
pub const CONTEXT: &str = "auditant 2026-11 record chain v1";
/// `prev` of the first record.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// One stored record. `hash` covers every other field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// Position in the trail, from 0.
    pub seq: u64,
    /// UTC RFC 3339 (`...Z`) time the caller gave the event.
    pub time: String,
    /// The caller's schema name for the body.
    pub schema: String,
    /// Which fingerprint key was in force (DESIGN section 3); covered by `hash`. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
    /// The previous record's `hash` ([`GENESIS`] for record 0).
    pub prev: String,
    /// The hash algorithm that produced `hash`.
    pub alg: String,
    /// The event body (canonical JSON).
    pub body: Value,
    /// The hash of every other field.
    pub hash: String,
}

/// What a caller supplies; `seq`, `prev`, `alg` and `hash` are filled in by the trail.
#[derive(Debug, Clone)]
pub struct Event {
    /// UTC RFC 3339 (`...Z`) time of the event.
    pub time: String,
    /// The caller's schema name for the body.
    pub schema: String,
    /// The fingerprint key id, if any; stored in the record envelope, not the body.
    pub key_id: Option<String>,
    /// The event body.
    pub body: Value,
}

/// Why a verification or an append failed.
///
/// `Error` is `#[non_exhaustive]`: a `match` in another crate needs a wildcard arm, so a later
/// variant is not a breaking change. Without it the match does not compile:
///
/// ```compile_fail,E0004
/// use auditant::Error;
/// fn f(e: Error) -> u8 {
///     match e {
///         Error::HashMismatch { .. } | Error::BrokenLink { .. } | Error::BadSeq { .. }
///         | Error::UnknownAlg { .. } | Error::BadTime { .. } | Error::SeqTooLarge { .. }
///         | Error::BadSignature | Error::Truncated { .. } | Error::CheckpointMismatch { .. }
///         | Error::UnsafeInteger { .. } | Error::Canonical(_) | Error::Conflict { .. }
///         | Error::StaleToken { .. } | Error::Pruned { .. } | Error::Corrupt(_)
///         | Error::Store(_) => 0,
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A record's stored hash is not the hash of its contents (it was edited).
    HashMismatch {
        /// The record whose stored hash is wrong.
        seq: u64,
    },
    /// A record's `prev` is not the previous record's hash (reordered or deleted).
    BrokenLink {
        /// The record whose `prev` does not match.
        seq: u64,
    },
    /// A record's `seq` is not the expected one.
    BadSeq {
        /// The `seq` the record carries.
        seq: u64,
        /// The `seq` it should carry at that position.
        expected: u64,
    },
    /// The record names a hash algorithm this build does not know.
    UnknownAlg {
        /// The record that names the algorithm.
        seq: u64,
        /// The algorithm name it gives.
        alg: String,
    },
    /// `time` is not UTC RFC 3339 of the form `YYYY-MM-DDTHH:MM:SS[.f+]Z`.
    BadTime {
        /// The record whose `time` is malformed.
        seq: u64,
    },
    /// `seq` exceeds 2^53 - 1, past which canonical JSON numbers are not exact.
    SeqTooLarge {
        /// The offending `seq`.
        seq: u64,
    },
    /// A checkpoint's signature does not verify under the key given (or is malformed).
    BadSignature,
    /// The trail is shorter than a checkpoint says it was: records were removed from the end (T3).
    Truncated {
        /// The `seq` the checkpoint covers.
        checkpoint_seq: u64,
        /// How many records the trail has.
        trail_len: u64,
    },
    /// The trail's record at the checkpoint's `seq` has a different hash: the trail was rewritten (T4).
    CheckpointMismatch {
        /// The record that differs from the checkpoint.
        seq: u64,
    },
    /// The trail has been pruned up to a signed anchor at `anchor_seq`, so the request cannot be answered
    /// as asked: [`SqliteTrail::verify_all`](crate::SqliteTrail::verify_all) needs the key to check the
    /// anchor (use `verify_anchored`), and a prune below the anchor is refused.
    Pruned {
        /// The `seq` of the stored anchor.
        anchor_seq: u64,
    },
    /// The body holds an integer outside -(2^53 - 1)..=(2^53 - 1). Canonical JSON would round it, so
    /// two different values would share one hash. Store such values as strings.
    UnsafeInteger {
        /// The record whose body holds the integer.
        seq: u64,
    },
    /// The record could not be canonicalised.
    Canonical(String),
    /// Another writer appended first (the single-writer guard refused this append).
    Conflict {
        /// The sequence number the append wanted.
        seq: u64,
    },
    /// A fencing token below the trail's stored epoch: the writer lost its lease. Nothing was
    /// written.
    StaleToken {
        /// The sequence number the append wanted.
        seq: u64,
        /// The fencing token presented.
        token: u64,
        /// The highest token the trail has accepted.
        epoch: u64,
    },
    /// Stored data is not what the trail wrote.
    Corrupt(String),
    /// The backing store failed.
    Store(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::HashMismatch { seq } => write!(f, "record {seq}: hash does not match contents"),
            Error::BrokenLink { seq } => write!(
                f,
                "record {seq}: prev does not match the previous record's hash"
            ),
            Error::BadSeq { seq, expected } => write!(f, "record {seq}: expected seq {expected}"),
            Error::UnknownAlg { seq, alg } => write!(f, "record {seq}: unknown alg {alg:?}"),
            Error::BadTime { seq } => write!(f, "record {seq}: time is not UTC RFC 3339 (...Z)"),
            Error::SeqTooLarge { seq } => write!(f, "record {seq}: seq exceeds 2^53 - 1"),
            Error::BadSignature => write!(f, "checkpoint signature does not verify"),
            Error::Truncated {
                checkpoint_seq,
                trail_len,
            } => write!(
                f,
                "trail has {trail_len} records but a checkpoint covers seq {checkpoint_seq}: records were removed from the end"
            ),
            Error::CheckpointMismatch { seq } => {
                write!(f, "record {seq} does not match the checkpoint's hash")
            }
            Error::UnsafeInteger { seq } => write!(
                f,
                "record {seq}: body integer is beyond 2^53 - 1 in magnitude; store it as a string"
            ),
            Error::Canonical(e) => write!(f, "canonicalisation failed: {e}"),
            Error::Conflict { seq } => write!(f, "append of record {seq} lost to another writer"),
            Error::StaleToken { seq, token, epoch } => write!(
                f,
                "append of record {seq} refused: fencing token {token} is below the trail's epoch {epoch}"
            ),
            Error::Pruned { anchor_seq } => write!(
                f,
                "the trail is pruned up to the anchor at seq {anchor_seq}"
            ),
            Error::Corrupt(e) => write!(f, "corrupt store: {e}"),
            Error::Store(e) => write!(f, "store error: {e}"),
        }
    }
}
impl std::error::Error for Error {}

/// Largest `seq` that RFC 8785 (IEEE-754 doubles) writes exactly.
const MAX_SEQ: u64 = (1 << 53) - 1;

/// True when every integer in `v` is one RFC 8785 writes exactly (floats are already doubles).
fn integers_exact(v: &Value) -> bool {
    match v {
        Value::Number(n) => match (n.as_u64(), n.as_i64()) {
            (Some(u), _) => u <= MAX_SEQ,
            (None, Some(i)) => i.unsigned_abs() <= MAX_SEQ,
            // A double. (Under serde_json's `arbitrary_precision`, a huge integer is not one.)
            (None, None) => n.is_f64(),
        },
        Value::Array(a) => a.iter().all(integers_exact),
        Value::Object(o) => o.values().all(integers_exact),
        _ => true,
    }
}

/// `YYYY-MM-DDTHH:MM:SS[.digits]Z`, ranges checked (no calendar-day check beyond 1..=31).
pub(crate) fn valid_time(t: &str) -> bool {
    let b = t.as_bytes();
    if b.len() < 20 || b[b.len() - 1] != b'Z' {
        return false;
    }
    let d = |i: usize, n: usize| -> Option<u32> {
        b.get(i..i + n)?.iter().try_fold(0u32, |a, c| {
            c.is_ascii_digit().then(|| a * 10 + u32::from(c - b'0'))
        })
    };
    let ok = b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':' && b[16] == b':';
    let frac = &b[19..b.len() - 1];
    let frac_ok = frac.is_empty()
        || (frac[0] == b'.' && frac.len() > 1 && frac[1..].iter().all(u8::is_ascii_digit));
    ok && frac_ok
        && d(0, 4).is_some()
        && matches!(d(5, 2), Some(1..=12))
        && matches!(d(8, 2), Some(1..=31))
        && matches!(d(11, 2), Some(0..=23))
        && matches!(d(14, 2), Some(0..=59))
        && matches!(d(17, 2), Some(0..=60))
}

fn to_hex(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Hash of a record: BLAKE3 `derive_key(CONTEXT, prev_hash_bytes || canonical_json(record without hash))`.
fn compute_hash(r: &Record) -> Result<String, Error> {
    if !integers_exact(&r.body) {
        return Err(Error::UnsafeInteger { seq: r.seq });
    }
    let mut v = serde_json::to_value(r).map_err(|e| Error::Canonical(e.to_string()))?;
    v.as_object_mut()
        .expect("record is an object")
        .remove("hash");
    let canon =
        serde_json_canonicalizer::to_vec(&v).map_err(|e| Error::Canonical(e.to_string()))?;
    let mut input = Vec::with_capacity(r.prev.len() + canon.len());
    input.extend_from_slice(r.prev.as_bytes());
    input.extend_from_slice(&canon);
    Ok(to_hex(&blake3::derive_key(CONTEXT, &input)))
}

/// Build the next record after `head` (`None` for an empty trail).
pub fn next_record(head: Option<&Record>, ev: Event) -> Result<Record, Error> {
    let (seq, prev) = match head {
        Some(h) => (h.seq + 1, h.hash.clone()),
        None => (0, GENESIS.to_string()),
    };
    if seq > MAX_SEQ {
        return Err(Error::SeqTooLarge { seq });
    }
    if !valid_time(&ev.time) {
        return Err(Error::BadTime { seq });
    }
    let mut r = Record {
        seq,
        time: ev.time,
        schema: ev.schema,
        key_id: ev.key_id,
        prev,
        alg: ALG_BLAKE3_V1.into(),
        body: ev.body,
        hash: String::new(),
    };
    r.hash = compute_hash(&r)?;
    Ok(r)
}

pub(crate) fn check_hash(r: &Record) -> Result<(), Error> {
    if compute_hash(r)? == r.hash {
        Ok(())
    } else {
        Err(Error::HashMismatch { seq: r.seq })
    }
}

/// Verify a whole trail from the start. Returns the head hash, or the FIRST broken record and why.
pub fn verify(records: &[Record]) -> Result<Option<String>, Error> {
    verify_segment(records, 0, GENESIS)
}

/// Verify a run of records that starts at `start_seq` and whose first `prev` must be `start_prev`
/// (use [`verify`] for a whole trail). This is how an exported segment is checked on its own; it
/// proves the segment is internally intact and links to `start_prev`, nothing about earlier records.
pub fn verify_segment(
    records: &[Record],
    start_seq: u64,
    start_prev: &str,
) -> Result<Option<String>, Error> {
    let mut prev = start_prev.to_string();
    for (i, r) in records.iter().enumerate() {
        let expected = start_seq + i as u64;
        if r.seq != expected {
            return Err(Error::BadSeq {
                seq: r.seq,
                expected,
            });
        }
        if r.seq > MAX_SEQ {
            return Err(Error::SeqTooLarge { seq: r.seq });
        }
        if !valid_time(&r.time) {
            return Err(Error::BadTime { seq: r.seq });
        }
        if r.alg != ALG_BLAKE3_V1 {
            return Err(Error::UnknownAlg {
                seq: r.seq,
                alg: r.alg.clone(),
            });
        }
        if r.prev != prev {
            return Err(Error::BrokenLink { seq: r.seq });
        }
        if compute_hash(r)? != r.hash {
            return Err(Error::HashMismatch { seq: r.seq });
        }
        prev = r.hash.clone();
    }
    Ok(records.last().map(|r| r.hash.clone()))
}

/// An in-memory trail: a test double for the real store (SQLite via PersistAnt, next step).
#[derive(Debug, Default)]
pub struct MemTrail {
    /// The records so far, in order.
    pub records: Vec<Record>,
}

impl MemTrail {
    /// Append an event and return the stored record.
    pub fn emit(&mut self, ev: Event) -> Result<&Record, Error> {
        let r = next_record(self.records.last(), ev)?;
        self.records.push(r);
        Ok(self.records.last().expect("just pushed"))
    }
}
