// SPDX-License-Identifier: MIT OR Apache-2.0

//! A trail stored through PersistAnt's kv (SQLite via the registry).
//!
//! Layout: `rec/<seq:020>` holds a record, written with `put_if_absent`; `head` holds `{seq, hash}`
//! and is advanced with ONE function, [`advance_head`], by compare-and-swap on the raw bytes.
//! (PersistAnt's typed `update_record` and fencing token are unreleased; swap in at ROADMAP row 11.)
//! A crash between the record write and the head advance leaves an orphan record that
//! [`SqliteTrail::open`] adopts after re-checking its link and hash.

use crate::chain::{Error, Event, Record, check_hash, next_record, verify};
use crate::checkpoint::{Checkpoint, CheckpointSigner};
use crate::fence;
use persistant::blocking::registry::{self, KvHandle};
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::registry::Endpoint;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The chain head: the last record's `seq` and `hash`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    /// The last record's `seq`.
    pub seq: u64,
    /// The last record's `hash`.
    pub hash: String,
    /// The highest fencing token that has written this head (0: none). A head stored before this
    /// field existed reads as 0, and a 0 is not written, so those bytes are unchanged.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub epoch: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A refused fencing token as the public error.
fn stale(r: fence::Refused, seq: u64) -> Error {
    match r {
        fence::Refused::StaleToken { token, epoch } => Error::StaleToken { seq, token, epoch },
    }
}

fn store_err(e: impl std::fmt::Display) -> Error {
    Error::Store(e.to_string())
}

/// A trail on a PersistAnt kv backend (SQLite, or a server through `open_backend`).
///
/// It is `Send` and `Sync`: it can move to another thread and be shared between threads (the
/// compiler checks this in `tests/send_sync.rs`). The check refuses a type that holds an `Rc`:
///
/// ```compile_fail
/// fn send<T: Send>() {}
/// struct HoldsRc(std::rc::Rc<u8>);
/// send::<HoldsRc>();
/// ```
pub struct SqliteTrail {
    kv: KvHandle,
    /// Key prefix (empty, or `<name>/`) so several trails can share one database.
    ns: String,
}

impl std::fmt::Debug for SqliteTrail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteTrail").finish_non_exhaustive()
    }
}

impl SqliteTrail {
    /// Open (creating if needed) a SQLite-backed trail at `path`, adopting an orphan record if a
    /// crash left one.
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::open_backend("sqlite", &Endpoint::path(path), "")
    }

    /// Open a trail on any PersistAnt kv backend that offers get, put-if-absent and
    /// compare-and-swap (`sqlite`; with the `postgres` / `mysql` features, those servers: pass a
    /// URL endpoint such as `Endpoint::url_env("AUDITANT_DB_URL")`). `namespace` prefixes every key
    /// (`<namespace>/`), so trails in one database stay apart; use "" for none.
    ///
    /// A server URL that names no TLS mode requires TLS (PersistAnt 0.19 and later), and `require` does not check the
    /// server's certificate: use `sslmode=verify-full` (MySQL `ssl-mode=VERIFY_IDENTITY`) over an untrusted network.
    /// A server without TLS is refused unless the URL says `sslmode=disable` (MySQL `ssl-mode=DISABLED`).
    pub fn open_backend(id: &str, endpoint: &Endpoint, namespace: &str) -> Result<Self, Error> {
        let ns = if namespace.is_empty() {
            String::new()
        } else {
            format!("{namespace}/")
        };
        let cap = |s: &str| CapabilityId::new(s).expect("literal capability id");
        let needs = ProviderNeeds::new(
            vec![
                cap("kv.get"),
                cap("kv.put_if_absent"),
                cap("kv.compare_and_swap"),
                cap("kv.delete"),
            ],
            Durability::Process,
        );
        let kv = registry::open_named(id, endpoint, &needs).map_err(store_err)?;
        let t = SqliteTrail { kv, ns };
        t.recover()?;
        Ok(t)
    }

    /// The current head, or `None` for an empty trail.
    fn head_key(&self) -> String {
        format!("{}head", self.ns)
    }

    fn rec_key(&self, seq: u64) -> String {
        format!("{}rec/{seq:020}", self.ns)
    }

    /// The current head, or `None` for an empty trail.
    pub fn head(&self) -> Result<Option<Head>, Error> {
        match self.kv.get(&self.head_key()).map_err(store_err)? {
            None => Ok(None),
            Some(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| Error::Corrupt(e.to_string())),
        }
    }

    fn record(&self, seq: u64) -> Result<Option<Record>, Error> {
        match self.kv.get(&self.rec_key(seq)).map_err(store_err)? {
            None => Ok(None),
            Some(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| Error::Corrupt(e.to_string())),
        }
    }

    /// Append an event after the current head.
    pub fn emit(&self, ev: Event) -> Result<Record, Error> {
        let head = self.head()?;
        self.emit_after(head, ev)
    }

    /// Append an event believing the head is `head`. Fails with [`Error::Conflict`] if another
    /// writer got there first: this is the single-writer guard (record `put_if_absent`, then the
    /// head compare-and-swap). Appending the same event after the same head again is the same
    /// append: it returns the stored record. A different event for that sequence number conflicts.
    pub fn emit_after(&self, head: Option<Head>, ev: Event) -> Result<Record, Error> {
        self.emit_after_fenced(head, ev, 0)
    }

    /// Append an event under a fencing token (a PersistAnt `Lease::token`, strictly greater for each
    /// later holder). A token below the head's epoch is refused with [`Error::StaleToken`] and
    /// nothing is written; otherwise the head's epoch becomes `token`. Token 0 is what
    /// [`emit`](Self::emit) uses, so it is refused once any fenced writer has written.
    pub fn emit_fenced(&self, ev: Event, token: u64) -> Result<Record, Error> {
        let head = self.head()?;
        self.emit_after_fenced(head, ev, token)
    }

    /// [`emit_after`](Self::emit_after) under a fencing token; see [`emit_fenced`](Self::emit_fenced).
    pub fn emit_after_fenced(
        &self,
        head: Option<Head>,
        ev: Event,
        token: u64,
    ) -> Result<Record, Error> {
        let next_seq = head.as_ref().map_or(0, |h| h.seq + 1);
        // The epoch checked is the larger of the one on the head you name and the stored one.
        let epoch = head
            .as_ref()
            .map_or(0, |h| h.epoch)
            .max(self.head()?.map_or(0, |h| h.epoch));
        // Refuse before writing the record, so a stale holder leaves nothing behind to adopt.
        fence::admit(epoch, token).map_err(|r| stale(r, next_seq))?;
        let prev_rec =
            match &head {
                Some(h) => Some(self.record(h.seq)?.ok_or_else(|| {
                    Error::Corrupt(format!("head names missing record {}", h.seq))
                })?),
                None => None,
            };
        let r = next_record(prev_rec.as_ref(), ev)?;
        let bytes = serde_json::to_vec(&r).map_err(store_err)?;
        let stored_now = self
            .kv
            .put_if_absent(&self.rec_key(r.seq), bytes, None)
            .map_err(store_err)?;
        // A record already stored at this sequence number is a conflict unless it is exactly `r`:
        // the same event after the same head is the same append, so a retry goes on to the head
        // step (which settles it if the head has already moved).
        if !stored_now && self.record(r.seq)?.as_ref() != Some(&r) {
            return Err(Error::Conflict { seq: r.seq });
        }
        let moved = self.advance_head(
            head.as_ref(),
            &Head {
                seq: r.seq,
                hash: r.hash.clone(),
                epoch: token,
            },
        );
        self.settle(moved, &r)?;
        Ok(r)
    }

    /// The outcome of moving the head to `r`. A `Conflict` is not a failure when the head already
    /// reaches a record that is exactly `r` (another opener's recovery moved it), so the append
    /// succeeded; a conflict over a different record stays a conflict.
    fn settle(&self, moved: Result<(), Error>, r: &Record) -> Result<(), Error> {
        match moved {
            Err(Error::Conflict { .. }) if self.landed(r)? => Ok(()),
            other => other,
        }
    }

    /// True when `r` is stored and the head has reached it (the head may have moved on).
    fn landed(&self, r: &Record) -> Result<bool, Error> {
        Ok(self.head()?.is_some_and(|h| h.seq >= r.seq) && self.record(r.seq)?.as_ref() == Some(r))
    }

    /// The ONE place the head moves (ROADMAP row 11 swaps its body for PersistAnt's typed helper).
    fn advance_head(&self, expected: Option<&Head>, new: &Head) -> Result<(), Error> {
        // The epoch is inside the bytes the compare-and-swap compares, so a stale token is refused
        // even when it raced past the check in `emit_after_fenced`.
        fence::admit(expected.map_or(0, |h| h.epoch), new.epoch).map_err(|r| stale(r, new.seq))?;
        let new_bytes = serde_json::to_vec(new).map_err(store_err)?;
        let ok = match expected {
            None => self
                .kv
                .put_if_absent(&self.head_key(), new_bytes, None)
                .map_err(store_err)?,
            Some(h) => {
                let old = serde_json::to_vec(h).map_err(store_err)?;
                self.kv
                    .compare_and_swap(&self.head_key(), &old, new_bytes, None)
                    .map_err(store_err)?
            }
        };
        if ok {
            Ok(())
        } else {
            Err(Error::Conflict { seq: new.seq })
        }
    }

    /// Adopt an orphan record (written but never made head) after checking it links to the head.
    fn recover(&self) -> Result<(), Error> {
        let head = self.head()?;
        let next = head.as_ref().map_or(0, |h| h.seq + 1);
        let Some(orphan) = self.record(next)? else {
            return Ok(());
        };
        let mut chain = match &head {
            Some(h) => vec![
                self.record(h.seq)?
                    .ok_or_else(|| Error::Corrupt("head names a missing record".into()))?,
            ],
            None => vec![],
        };
        // Check just the link and the hash of the orphan, not the whole trail.
        let anchor = chain.pop();
        let expected_prev = anchor
            .as_ref()
            .map_or(crate::chain::GENESIS.to_string(), |r| r.hash.clone());
        if orphan.prev != expected_prev || orphan.seq != next {
            return Err(Error::Corrupt(format!(
                "orphan record {next} does not link to the head"
            )));
        }
        check_hash(&orphan)?;
        let moved = self.advance_head(
            head.as_ref(),
            &Head {
                seq: orphan.seq,
                hash: orphan.hash.clone(),
                epoch: head.as_ref().map_or(0, |h| h.epoch),
            },
        );
        self.settle(moved, &orphan)
    }

    fn anchor_key(&self) -> String {
        format!("{}anchor", self.ns)
    }

    fn ck_key(&self, seq: u64) -> String {
        format!("{}ck/{seq:020}", self.ns)
    }

    /// Store a checkpoint at `ck/<seq>`. A checkpoint is write-once: returns `Ok(false)` and leaves
    /// the stored one untouched if that `seq` already has one. The checkpoint is only as safe as the
    /// store: the claim T3/T4 needs a copy the trail's writer cannot alter, so also export it.
    pub fn write_checkpoint(&self, cp: &Checkpoint) -> Result<bool, Error> {
        let bytes = serde_json::to_vec(cp).map_err(store_err)?;
        self.kv
            .put_if_absent(&self.ck_key(cp.seq), bytes, None)
            .map_err(store_err)
    }

    /// The checkpoint stored for `seq`, if any.
    pub fn checkpoint(&self, seq: u64) -> Result<Option<Checkpoint>, Error> {
        match self.kv.get(&self.ck_key(seq)).map_err(store_err)? {
            None => Ok(None),
            Some(b) => {
                let cp: Checkpoint =
                    serde_json::from_slice(&b).map_err(|e| Error::Corrupt(e.to_string()))?;
                if cp.seq != seq {
                    return Err(Error::Corrupt(format!(
                        "checkpoint stored at {seq} says seq {}",
                        cp.seq
                    )));
                }
                Ok(Some(cp))
            }
        }
    }

    /// The checkpoint with the highest `seq` at or below the head, found by reading down from the
    /// head (cost: up to head+1 reads; with [`emit_checkpointed`](Self::emit_checkpointed) at most
    /// `every` reads).
    pub fn latest_checkpoint(&self) -> Result<Option<Checkpoint>, Error> {
        let Some(h) = self.head()? else {
            return Ok(None);
        };
        for seq in (0..=h.seq).rev() {
            if let Some(cp) = self.checkpoint(seq)? {
                return Ok(Some(cp));
            }
        }
        Ok(None)
    }

    /// Append an event; if the new record's `seq + 1` is a multiple of `every` (so `every = 100`
    /// checkpoints records 99, 199, ...), also sign and store a checkpoint over it at the caller's
    /// `time`. `every` of 0 is refused. If the checkpoint step fails the record is already
    /// appended: the error is returned and the next multiple is unaffected.
    pub fn emit_checkpointed(
        &self,
        ev: Event,
        every: u64,
        time: &str,
        signer: &impl CheckpointSigner,
    ) -> Result<(Record, Option<Checkpoint>), Error> {
        if every == 0 {
            return Err(Error::Store(
                "checkpoint interval must be at least 1".into(),
            ));
        }
        let r = self.emit(ev)?;
        self.checkpoint_after(r, every, time, signer)
    }

    /// [`emit_checkpointed`](Self::emit_checkpointed) for a writer that holds a fencing token: the
    /// append is [`emit_fenced`](Self::emit_fenced), so a token below the trail's epoch is refused
    /// with [`Error::StaleToken`] and nothing is appended or signed.
    pub fn emit_checkpointed_fenced(
        &self,
        ev: Event,
        every: u64,
        time: &str,
        signer: &impl CheckpointSigner,
        token: u64,
    ) -> Result<(Record, Option<Checkpoint>), Error> {
        if every == 0 {
            return Err(Error::Store(
                "checkpoint interval must be at least 1".into(),
            ));
        }
        let r = self.emit_fenced(ev, token)?;
        self.checkpoint_after(r, every, time, signer)
    }

    /// Sign and store a checkpoint over `r` when its `seq + 1` is a multiple of `every`.
    fn checkpoint_after(
        &self,
        r: Record,
        every: u64,
        time: &str,
        signer: &impl CheckpointSigner,
    ) -> Result<(Record, Option<Checkpoint>), Error> {
        if !(r.seq + 1).is_multiple_of(every) {
            return Ok((r, None));
        }
        let cp = Checkpoint::sign(&r, time, signer)?;
        self.write_checkpoint(&cp)?;
        Ok((r, Some(cp)))
    }

    /// Read the whole trail and verify it against `cp` under `key` (T3/T4); returns the head hash.
    pub fn verify_against(
        &self,
        cp: &Checkpoint,
        key: &crate::VerifyingKey,
    ) -> Result<Option<String>, Error> {
        let mut records = Vec::new();
        let mut seq = 0;
        while let Some(r) = self.record(seq)? {
            records.push(r);
            seq += 1;
        }
        cp.verify_trail(&records, key)
    }

    /// Read every record in order and verify the whole trail against the stored head; returns the head hash. A record missing at
    /// either end, or a record at the head's `seq` whose hash is not the head's, is an error.
    pub fn verify_all(&self) -> Result<Option<String>, Error> {
        if let Some(a) = self.anchor()? {
            return Err(Error::Pruned { anchor_seq: a.seq });
        }
        let mut records = Vec::new();
        let mut seq = 0;
        while let Some(r) = self.record(seq)? {
            records.push(r);
            seq += 1;
        }
        if let Some(h) = self.head()? {
            // The head names `h.seq`: that record must be there and must be the one the head's hash names. A record past the
            // head (written, head not yet moved) is not an error here.
            match records.get(h.seq as usize) {
                None => {
                    return Err(Error::Corrupt(format!(
                        "record {} is missing: the head names seq {}",
                        records.len(),
                        h.seq
                    )));
                }
                Some(r) if r.hash != h.hash => {
                    return Err(Error::Corrupt(format!(
                        "record {} does not match the head's hash",
                        h.seq
                    )));
                }
                Some(_) => {}
            }
        }
        verify(&records)
    }

    /// Read records `first..=last` (clamped to the head) as a verified [`Segment`](crate::export::Segment) ready to export
    /// with [`Segment::to_jsonl`](crate::export::Segment::to_jsonl). Reads only; the store is not changed.
    pub fn export_segment(&self, first: u64, last: u64) -> Result<crate::export::Segment, Error> {
        let mut records = Vec::new();
        for seq in first..=last {
            match self.record(seq)? {
                Some(r) => records.push(r),
                None => break,
            }
        }
        crate::export::Segment::new(records)
    }

    /// Remove records `..=cp.seq` once `cp` is a checkpoint signed under `key` that this trail
    /// matches, keeping `cp` as the trail's anchor; returns how many records were removed. The
    /// head record stays, so `cp.seq` must be below it. A later prune must go further than the
    /// anchor. Verify afterwards with [`verify_anchored`](Self::verify_anchored).
    pub fn prune(&self, cp: &Checkpoint, key: &crate::VerifyingKey) -> Result<u64, Error> {
        cp.check_signature(key)?;
        let anchor = self.anchor()?;
        if let Some(a) = &anchor
            && cp.seq <= a.seq
        {
            return Err(Error::Pruned { anchor_seq: a.seq });
        }
        let head = self
            .head()?
            .ok_or_else(|| Error::Corrupt("an empty trail has nothing to prune".into()))?;
        if cp.seq >= head.seq {
            return Err(Error::Truncated {
                checkpoint_seq: cp.seq,
                trail_len: head.seq,
            });
        }
        // The records from the current start up to the checkpoint must be intact and end at it.
        let (first, prev) = match &anchor {
            Some(a) => (a.seq + 1, a.hash.clone()),
            None => (0, crate::chain::GENESIS.to_string()),
        };
        let records = self.read_range(first, cp.seq)?;
        let at = crate::chain::verify_segment(&records, first, &prev)?;
        if at.as_deref() != Some(cp.hash.as_str()) {
            return Err(Error::CheckpointMismatch { seq: cp.seq });
        }
        // Anchor first, records second: a crash in between leaves records the anchor already covers.
        self.store_anchor(anchor.as_ref(), cp)?;
        for seq in first..=cp.seq {
            self.kv.delete(&self.rec_key(seq)).map_err(store_err)?;
        }
        Ok(cp.seq + 1 - first)
    }

    /// The signed checkpoint the trail was pruned up to, if it has been pruned.
    pub fn anchor(&self) -> Result<Option<Checkpoint>, Error> {
        match self.kv.get(&self.anchor_key()).map_err(store_err)? {
            None => Ok(None),
            Some(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| Error::Corrupt(e.to_string())),
        }
    }

    fn store_anchor(&self, old: Option<&Checkpoint>, new: &Checkpoint) -> Result<(), Error> {
        let bytes = serde_json::to_vec(new).map_err(store_err)?;
        let ok = match old {
            None => self
                .kv
                .put_if_absent(&self.anchor_key(), bytes, None)
                .map_err(store_err)?,
            Some(o) => {
                let old = serde_json::to_vec(o).map_err(store_err)?;
                self.kv
                    .compare_and_swap(&self.anchor_key(), &old, bytes, None)
                    .map_err(store_err)?
            }
        };
        if ok {
            Ok(())
        } else {
            Err(Error::Conflict { seq: new.seq })
        }
    }

    /// Records `first..=last`, each of which must exist.
    fn read_range(&self, first: u64, last: u64) -> Result<Vec<Record>, Error> {
        (first..=last)
            .map(|seq| {
                self.record(seq)?
                    .ok_or_else(|| Error::Corrupt(format!("record {seq} is missing")))
            })
            .collect()
    }

    /// Verify the trail from its anchor (or from the start when it was never pruned) under `key`;
    /// returns the head hash. Checks the anchor's signature, that every remaining record chains
    /// from it, and that nothing is missing before the head.
    pub fn verify_anchored(&self, key: &crate::VerifyingKey) -> Result<Option<String>, Error> {
        let anchor = self.anchor()?;
        let head = self.head()?;
        let (first, prev) = match &anchor {
            Some(a) => {
                a.check_signature(key)?;
                (a.seq + 1, a.hash.clone())
            }
            None => (0, crate::chain::GENESIS.to_string()),
        };
        let Some(head) = head else {
            return match anchor {
                None => Ok(None),
                Some(_) => Err(Error::Corrupt("an anchor but no head".into())),
            };
        };
        if head.seq + 1 < first {
            return Err(Error::Corrupt("the head is below the anchor".into()));
        }
        let records = if head.seq + 1 == first {
            Vec::new()
        } else {
            self.read_range(first, head.seq)?
        };
        let end = crate::chain::verify_segment(&records, first, &prev)?;
        if let Some(r) = records.last()
            && r.hash != head.hash
        {
            return Err(Error::Corrupt(format!(
                "record {} does not match the head's hash",
                head.seq
            )));
        }
        Ok(end.or(anchor.map(|a| a.hash)))
    }

    /// Test and diagnostic access: write a raw value (used by the negative-control tests).
    #[doc(hidden)]
    pub fn raw(&self) -> &KvHandle {
        &self.kv
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev_by(n: u64, who: &str) -> Event {
        Event {
            time: "2026-12-18T00:00:00Z".into(),
            schema: "t/1".into(),
            key_id: None,
            body: json!({"writer": who, "n": n}),
        }
    }

    /// `landed` is how an append that lost the head compare-and-swap decides whether its own record
    /// got in. It must compare the whole record, not just that something sits at that sequence number.
    #[test]
    fn landed_means_this_exact_record_is_stored_and_the_head_has_reached_it() {
        let dir = tempfile::tempdir().unwrap();
        let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
        let r0 = t.emit(ev_by(0, "a")).unwrap();
        let r1 = t.emit(ev_by(1, "a")).unwrap();
        assert!(t.landed(&r0).unwrap());
        assert!(t.landed(&r1).unwrap()); // the head has moved past r0, r0 is still ours
        // another writer's record for the same sequence number: a different body, a valid hash
        let other = next_record(Some(&r0), ev_by(1, "b")).unwrap();
        assert_eq!(other.seq, r1.seq);
        assert_ne!(other.hash, r1.hash);
        assert!(
            !t.landed(&other).unwrap(),
            "a different record at the same seq is not ours"
        );
        // a record the head has not reached
        let next = next_record(Some(&r1), ev_by(2, "a")).unwrap();
        assert!(!t.landed(&next).unwrap());
    }

    /// `settle` turns a lost head race into success only for a record that is already in; both the
    /// append and the open-time recovery go through it.
    #[test]
    fn settle_keeps_a_conflict_unless_the_record_is_already_in() {
        let dir = tempfile::tempdir().unwrap();
        let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
        let r0 = t.emit(ev_by(0, "a")).unwrap();
        let conflict = || Err(Error::Conflict { seq: 1 });
        // ours and in: the conflict is not a failure
        assert!(t.settle(conflict(), &r0).is_ok());
        // another writer's record for the same seq, and one the head has not reached: still a conflict
        let other = next_record(None, ev_by(0, "b")).unwrap();
        assert!(matches!(
            t.settle(conflict(), &other),
            Err(Error::Conflict { .. })
        ));
        let ahead = next_record(Some(&r0), ev_by(1, "a")).unwrap();
        assert!(matches!(
            t.settle(conflict(), &ahead),
            Err(Error::Conflict { .. })
        ));
        // a success stays a success, another error passes through
        assert!(t.settle(Ok(()), &ahead).is_ok());
        assert!(matches!(
            t.settle(Err(Error::Corrupt("x".into())), &r0),
            Err(Error::Corrupt(_))
        ));
    }

    fn ev(n: u64) -> Event {
        Event {
            time: "2026-12-19T00:00:00Z".into(),
            schema: "t/1".into(),
            key_id: None,
            body: json!({"n": n}),
        }
    }

    fn open(dir: &tempfile::TempDir) -> SqliteTrail {
        SqliteTrail::open(&dir.path().join("t.db")).unwrap()
    }

    fn raw_head(t: &SqliteTrail) -> String {
        String::from_utf8(t.kv.get(&t.head_key()).unwrap().unwrap()).unwrap()
    }

    /// Known-bad control: a head that always writes `epoch` is NOT the bytes an earlier version
    /// stored, so the head compare-and-swap (which compares bytes) would fail on every existing trail.
    #[test]
    fn a_plain_epoch_field_would_change_the_stored_bytes_and_ours_does_not() {
        #[derive(Serialize)]
        struct PlainEpoch {
            seq: u64,
            hash: String,
            epoch: u64,
        }
        let before = r#"{"seq":3,"hash":"ab"}"#;
        let bad = serde_json::to_string(&PlainEpoch {
            seq: 3,
            hash: "ab".into(),
            epoch: 0,
        })
        .unwrap();
        assert_ne!(bad, before);
        let ours = serde_json::to_string(&Head {
            seq: 3,
            hash: "ab".into(),
            epoch: 0,
        })
        .unwrap();
        assert_eq!(ours, before);
        let read: Head = serde_json::from_str(before).unwrap();
        assert_eq!(read.epoch, 0);
    }

    /// Migration: a head written without an epoch (as before this field) reads as epoch 0, and an
    /// append on that trail still succeeds, so existing trails keep working.
    #[test]
    fn a_head_stored_without_an_epoch_reads_as_zero_and_takes_appends() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        t.emit(ev(0)).unwrap();
        let r1 = t.emit(ev(1)).unwrap();
        // With epoch 0 the stored head is exactly the bytes of the earlier format.
        let old = format!(r#"{{"seq":1,"hash":"{}"}}"#, r1.hash);
        assert_eq!(raw_head(&t), old);
        let h = t.head().unwrap().unwrap();
        assert_eq!((h.seq, h.epoch), (1, 0));
        let r2 = t.emit(ev(2)).unwrap();
        assert_eq!(r2.seq, 2);
        assert!(t.verify_all().unwrap().is_some());
    }

    #[test]
    fn a_later_token_fences_out_an_earlier_holder_and_the_refusal_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let a = open(&dir);
        let b = open(&dir);
        a.emit_fenced(ev(0), 1).unwrap();
        b.emit_fenced(ev(1), 2).unwrap();
        assert_eq!(a.head().unwrap().unwrap().epoch, 2);
        // a wakes up: its head read is current, its token is not
        let before = a.head().unwrap().unwrap();
        let e = a.emit_fenced(ev(2), 1).unwrap_err();
        assert!(
            matches!(
                e,
                Error::StaleToken {
                    seq: 2,
                    token: 1,
                    epoch: 2
                }
            ),
            "{e:?}"
        );
        assert_eq!(a.head().unwrap().unwrap(), before);
        assert!(a.record(2).unwrap().is_none(), "no orphan left behind");
        // the current holder keeps writing under its token
        assert_eq!(b.emit_fenced(ev(2), 2).unwrap().seq, 2);
        // a higher token takes over
        assert_eq!(a.emit_fenced(ev(3), 3).unwrap().seq, 3);
        assert_eq!(a.head().unwrap().unwrap().epoch, 3);
        assert!(a.verify_all().unwrap().is_some());
    }

    /// Known-bad control for the test above: without a token (token 0 on an unfenced trail) the same
    /// sequence of appends is admitted, so the refusal above comes from the epoch.
    #[test]
    fn control_an_unfenced_trail_admits_every_writer() {
        let dir = tempfile::tempdir().unwrap();
        let a = open(&dir);
        let b = open(&dir);
        a.emit(ev(0)).unwrap();
        b.emit(ev(1)).unwrap();
        assert_eq!(a.emit(ev(2)).unwrap().seq, 2);
        assert_eq!(a.head().unwrap().unwrap().epoch, 0);
    }

    #[test]
    fn an_unfenced_append_is_refused_once_a_fenced_writer_has_written() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        t.emit_fenced(ev(0), 5).unwrap();
        assert!(matches!(
            t.emit(ev(1)),
            Err(Error::StaleToken {
                seq: 1,
                token: 0,
                epoch: 5
            })
        ));
        assert_eq!(t.head().unwrap().unwrap().seq, 0);
    }

    /// A writer from before this change re-serializes the head without `epoch`; against a head that
    /// has one, those bytes differ, so its compare-and-swap loses and nothing moves.
    #[test]
    fn a_writer_that_drops_the_epoch_loses_the_head_swap() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        let r0 = t.emit_fenced(ev(0), 4).unwrap();
        let stored = t.head().unwrap().unwrap();
        assert_eq!(stored.epoch, 4);
        let as_old_writer = Head {
            seq: stored.seq,
            hash: stored.hash.clone(),
            epoch: 0,
        };
        let next = next_record(Some(&r0), ev(1)).unwrap();
        let moved = t.advance_head(
            Some(&as_old_writer),
            &Head {
                seq: next.seq,
                hash: next.hash,
                epoch: 0,
            },
        );
        assert!(matches!(moved, Err(Error::Conflict { .. })), "{moved:?}");
        assert_eq!(t.head().unwrap().unwrap(), stored);
    }

    /// Retry semantics: appending the same event after the same head twice is one append. The second
    /// call finds its own record already stored (and the head moved) and returns it; a different
    /// event for that sequence number is still a conflict.
    #[test]
    fn an_identical_retry_of_a_stored_append_returns_the_same_record() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        let head = t.emit(ev(0)).map(|r| Head {
            seq: r.seq,
            hash: r.hash,
            epoch: 0,
        });
        let head = head.unwrap();
        let first = t.emit_after(Some(head.clone()), ev(1)).unwrap();
        let again = t.emit_after(Some(head.clone()), ev(1)).unwrap();
        assert_eq!(first, again);
        assert_eq!(t.head().unwrap().unwrap().seq, 1);
        assert_eq!(
            t.verify_all().unwrap().as_deref(),
            Some(first.hash.as_str())
        );
        // a different event after the same head is another writer's append: still a conflict
        assert!(matches!(
            t.emit_after(Some(head), ev(9)),
            Err(Error::Conflict { seq: 1 })
        ));
    }

    /// A different event for a sequence number whose record is already stored, with the head not yet
    /// moved to it, is another writer's append: it conflicts and the head stays where it is.
    #[test]
    fn a_different_event_over_a_stored_record_conflicts_and_leaves_the_head() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        let r0 = t.emit(ev(0)).unwrap();
        let head = t.head().unwrap().unwrap();
        let other = next_record(Some(&r0), ev(1)).unwrap();
        t.kv.put_if_absent(&t.rec_key(1), serde_json::to_vec(&other).unwrap(), None)
            .unwrap();
        let e = t.emit_after(Some(head.clone()), ev(9)).unwrap_err();
        assert!(matches!(e, Error::Conflict { seq: 1 }), "{e:?}");
        assert_eq!(t.head().unwrap().unwrap(), head);
        assert_eq!(t.record(1).unwrap().unwrap(), other);
    }

    /// The same retry when the first attempt stored its record and never moved the head.
    #[test]
    fn an_identical_retry_after_an_unmoved_head_moves_it() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        let r0 = t.emit(ev(0)).unwrap();
        let head = t.head().unwrap().unwrap();
        let orphan = next_record(Some(&r0), ev(1)).unwrap();
        t.kv.put_if_absent(&t.rec_key(1), serde_json::to_vec(&orphan).unwrap(), None)
            .unwrap();
        let again = t.emit_after(Some(head), ev(1)).unwrap();
        assert_eq!(again, orphan);
        assert_eq!(t.head().unwrap().unwrap().seq, 1);
    }

    /// `recover` adopts an orphan under the epoch already stored, so it neither lowers it nor is refused.
    #[test]
    fn recover_keeps_the_stored_epoch() {
        let dir = tempfile::tempdir().unwrap();
        let t = open(&dir);
        let r0 = t.emit_fenced(ev(0), 7).unwrap();
        // an orphan: the record is stored, the head never moved
        let orphan = next_record(Some(&r0), ev(1)).unwrap();
        t.kv.put_if_absent(&t.rec_key(1), serde_json::to_vec(&orphan).unwrap(), None)
            .unwrap();
        t.recover().unwrap();
        let h = t.head().unwrap().unwrap();
        assert_eq!((h.seq, h.epoch), (1, 7));
    }
}
