// SPDX-License-Identifier: MIT OR Apache-2.0

//! ROADMAP row 12, plain-file trail: a test-only build of the design in docs/OPEN-ROWS.md, built
//! without a consumer (rule 6.31) and not announced. There is no public API: this module exists only
//! under `cfg(test)`. The writer guard is `create_exclusive("rec/<seq>")`: whoever creates the file
//! wins, so the store needs no compare-and-swap and no stored head. The head is the highest `rec/`
//! key; a record either exists or does not, so there is no crash orphan to adopt.

use crate::chain::{Error, Event, Record, next_record, verify};
use crate::checkpoint::Checkpoint;
use persistant::blocking::registry::{self, BlobHandle, KvHandle};
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::registry::Endpoint;
use std::path::Path;

fn key(seq: u64) -> String {
    format!("rec/{seq:020}")
}

fn ck_key(seq: u64) -> String {
    format!("ck/{seq:020}")
}

fn store_err(e: impl std::fmt::Display) -> Error {
    Error::Store(e.to_string())
}

pub(crate) struct PlainTrail {
    kv: KvHandle,
    lists: std::cell::Cell<u64>,
    /// The head this handle last saw (`None`: not looked up yet). It is only a hint: a create that
    /// loses the race is how a stale one is noticed, and the trail is listed again then.
    hint: std::cell::Cell<Option<Option<u64>>>,
}

impl PlainTrail {
    pub(crate) fn open(dir: &Path) -> Result<Self, Error> {
        let caps = ["blob.read", "blob.list", "blob.create_exclusive"]
            .iter()
            .map(|c| CapabilityId::new(c.to_string()).expect("literal capability id"))
            .collect();
        let needs = ProviderNeeds::new(caps, Durability::Volatile);
        let kv = registry::open_named("fs", &Endpoint::path(dir), &needs).map_err(store_err)?;
        Ok(PlainTrail {
            kv,
            lists: std::cell::Cell::new(0),
            hint: std::cell::Cell::new(None),
        })
    }

    /// How many times the trail has listed `rec/` to find its head.
    #[cfg(test)]
    pub(crate) fn list_runs(&self) -> u64 {
        self.lists.get()
    }

    fn blob(&self) -> BlobHandle<'_> {
        self.kv.blob().expect("opened with blob needs")
    }

    /// The highest sequence number among the keys under `prefix` (`rec/` or `ck/`), listed in
    /// pages of 1000; `None` when there are none.
    fn highest_under(&self, prefix: &str) -> Result<Option<u64>, Error> {
        let (mut after, mut last) = (None::<String>, None::<String>);
        loop {
            let page = self
                .blob()
                .list(prefix, after.as_deref(), 1000)
                .map_err(store_err)?;
            if let Some(e) = page.entries.last() {
                last = Some(e.key.clone());
            }
            match page.next {
                Some(n) => after = Some(n),
                None => break,
            }
        }
        last.map(|k| {
            k.strip_prefix(prefix)
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| Error::Corrupt(format!("unexpected key {k:?}")))
        })
        .transpose()
    }

    /// The highest sequence number present, or `None` for an empty trail.
    pub(crate) fn head_seq(&self) -> Result<Option<u64>, Error> {
        self.lists.set(self.lists.get() + 1);
        self.highest_under("rec/")
    }

    pub(crate) fn record(&self, seq: u64) -> Result<Option<Record>, Error> {
        match self.blob().read(&key(seq)).map_err(store_err)? {
            None => Ok(None),
            Some(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| Error::Corrupt(e.to_string())),
        }
    }

    /// Append believing the head is `head` (a sequence number). `Conflict` if someone created the
    /// next record first.
    pub(crate) fn emit_after(&self, head: Option<u64>, ev: Event) -> Result<Record, Error> {
        let prev = match head {
            Some(h) => Some(
                self.record(h)?
                    .ok_or_else(|| Error::Corrupt(format!("head names missing record {h}")))?,
            ),
            None => None,
        };
        let r = next_record(prev.as_ref(), ev)?;
        let bytes = serde_json::to_vec(&r).map_err(store_err)?;
        if self
            .blob()
            .create_exclusive(&key(r.seq), bytes)
            .map_err(store_err)?
        {
            Ok(r)
        } else {
            Err(Error::Conflict { seq: r.seq })
        }
    }

    /// Append after the head this handle last saw, listing the trail only for the first append and
    /// after losing a race (another handle wrote since): the hint can be behind, never trusted.
    pub(crate) fn emit(&self, ev: Event) -> Result<Record, Error> {
        let mut last = None;
        for _ in 0..8 {
            let head = match self.hint.get() {
                Some(h) => h,
                None => self.head_seq()?,
            };
            match self.emit_after(head, ev.clone()) {
                Ok(r) => {
                    self.hint.set(Some(Some(r.seq)));
                    return Ok(r);
                }
                Err(e @ (Error::Conflict { .. } | Error::Corrupt(_))) => {
                    self.hint.set(None); // look again
                    last = Some(e);
                }
                Err(e) => return Err(e),
            }
        }
        Err(last.expect("the loop ran"))
    }

    /// Store a checkpoint at `ck/<seq>`. A row is write-once: the same checkpoint again is `Ok`,
    /// a different one for that `seq` is `Conflict` and the stored row stays.
    pub(crate) fn write_checkpoint(&self, cp: &Checkpoint) -> Result<(), Error> {
        let bytes = serde_json::to_vec(cp).map_err(store_err)?;
        if self
            .blob()
            .create_exclusive(&ck_key(cp.seq), bytes)
            .map_err(store_err)?
        {
            return Ok(());
        }
        match self.checkpoint(cp.seq)? {
            Some(stored) if stored == *cp => Ok(()),
            _ => Err(Error::Conflict { seq: cp.seq }),
        }
    }

    /// The checkpoint stored for `seq`, if any.
    pub(crate) fn checkpoint(&self, seq: u64) -> Result<Option<Checkpoint>, Error> {
        match self.blob().read(&ck_key(seq)).map_err(store_err)? {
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

    /// The checkpoint with the highest `seq`, found by listing `ck/`.
    pub(crate) fn latest_checkpoint(&self) -> Result<Option<Checkpoint>, Error> {
        match self.highest_under("ck/")? {
            None => Ok(None),
            Some(seq) => self.checkpoint(seq),
        }
    }

    pub(crate) fn verify_all(&self) -> Result<Option<String>, Error> {
        let mut records = Vec::new();
        while let Some(r) = self.record(records.len() as u64)? {
            records.push(r);
        }
        verify(&records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SigningKey, VerifyingKey};
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::process::Command;

    const WINS: u64 = 40;
    const DIR: &str = "AUDITANT_PLAIN_DIR";
    const ID: &str = "AUDITANT_PLAIN_ID";

    fn ev(n: u64, who: &str) -> Event {
        Event {
            time: "2026-12-18T00:00:00Z".into(),
            schema: "plain/1".into(),
            key_id: None,
            body: json!({"writer": who, "n": n}),
        }
    }

    fn signer() -> (SigningKey, VerifyingKey) {
        let k = SigningKey::from_bytes(&[7u8; 32]);
        let v = k.verifying_key();
        (k, v)
    }

    fn cp_at(t: &PlainTrail, seq: u64) -> Checkpoint {
        let r = t.record(seq).unwrap().unwrap();
        Checkpoint::sign(&r, "2026-12-25T00:00:00Z", &signer().0).unwrap()
    }

    fn trail_of(n: u64) -> (tempfile::TempDir, PlainTrail) {
        let d = tempfile::tempdir().unwrap();
        let t = PlainTrail::open(d.path()).unwrap();
        for i in 0..n {
            t.emit(ev(i, "x")).unwrap();
        }
        (d, t)
    }

    fn ck_path(d: &Path, seq: u64) -> std::path::PathBuf {
        d.join("ck").join(format!("{seq:020}"))
    }

    #[test]
    fn a_written_checkpoint_reads_back_equal() {
        let (_d, t) = trail_of(4);
        let cp = cp_at(&t, 3);
        t.write_checkpoint(&cp).unwrap();
        assert_eq!(t.checkpoint(3).unwrap(), Some(cp));
    }

    #[test]
    fn no_checkpoint_reads_as_none_and_the_latest_of_an_empty_trail_is_none() {
        let (_d, t) = trail_of(2);
        assert_eq!(t.checkpoint(1).unwrap(), None);
        assert_eq!(t.latest_checkpoint().unwrap(), None);
        let (_e, empty) = trail_of(0);
        assert_eq!(empty.latest_checkpoint().unwrap(), None);
    }

    #[test]
    fn the_latest_is_the_highest_seq_not_the_last_written() {
        let (_d, t) = trail_of(12);
        for seq in [9, 11, 2, 10] {
            t.write_checkpoint(&cp_at(&t, seq)).unwrap();
        }
        // 9 sorts after 10 and 11 unless the key is zero-padded.
        assert_eq!(t.latest_checkpoint().unwrap().unwrap().seq, 11);
    }

    #[test]
    fn a_second_different_checkpoint_for_one_seq_conflicts_and_keeps_the_first() {
        let (_d, t) = trail_of(3);
        let first = cp_at(&t, 2);
        let other = Checkpoint::sign(
            &t.record(2).unwrap().unwrap(),
            "2026-12-25T00:00:01Z",
            &signer().0,
        )
        .unwrap();
        t.write_checkpoint(&first).unwrap();
        assert_eq!(t.write_checkpoint(&other), Err(Error::Conflict { seq: 2 }));
        assert_eq!(t.checkpoint(2).unwrap(), Some(first));
    }

    #[test]
    fn the_same_checkpoint_written_twice_is_ok() {
        let (_d, t) = trail_of(3);
        let cp = cp_at(&t, 2);
        t.write_checkpoint(&cp).unwrap();
        t.write_checkpoint(&cp).unwrap();
        assert_eq!(t.checkpoint(2).unwrap(), Some(cp));
    }

    #[test]
    fn a_row_stored_under_another_seq_is_corrupt() {
        let (d, t) = trail_of(8);
        t.write_checkpoint(&cp_at(&t, 3)).unwrap();
        std::fs::write(
            ck_path(d.path(), 3),
            serde_json::to_vec(&cp_at(&t, 7)).unwrap(),
        )
        .unwrap();
        assert!(matches!(t.checkpoint(3), Err(Error::Corrupt(_))));
    }

    #[test]
    fn checkpoints_do_not_change_the_record_head_or_make_the_trail_list_again() {
        let (_d, t) = trail_of(5);
        let (head, lists) = (t.head_seq().unwrap(), t.list_runs());
        for seq in 0..5 {
            t.write_checkpoint(&cp_at(&t, seq)).unwrap();
        }
        assert_eq!(t.list_runs(), lists, "writing rows never lists the trail");
        assert_eq!(t.head_seq().unwrap(), head);
        assert_eq!(
            t.verify_all().unwrap(),
            t.record(4).unwrap().map(|r| r.hash)
        );
    }

    #[test]
    fn a_checkpointed_plain_trail_verifies_against_the_checkpoint() {
        let (_d, t) = trail_of(6);
        t.write_checkpoint(&cp_at(&t, 3)).unwrap();
        let cp = t.latest_checkpoint().unwrap().unwrap();
        let records: Vec<_> = (0..6).map(|i| t.record(i).unwrap().unwrap()).collect();
        assert_eq!(
            cp.verify_trail(&records, &signer().1).unwrap(),
            Some(records[5].hash.clone())
        );
    }

    #[test]
    fn a_tampered_checkpoint_row_fails_its_signature_check() {
        let (d, t) = trail_of(4);
        t.write_checkpoint(&cp_at(&t, 3)).unwrap();
        let mut cp = t.checkpoint(3).unwrap().unwrap();
        let flipped = if cp.sig.starts_with('0') { "1" } else { "0" };
        cp.sig.replace_range(0..1, flipped);
        std::fs::write(ck_path(d.path(), 3), serde_json::to_vec(&cp).unwrap()).unwrap();
        let read = t.checkpoint(3).unwrap().unwrap();
        assert_eq!(read.check_signature(&signer().1), Err(Error::BadSignature));
    }

    #[test]
    fn appends_after_the_first_do_not_list_the_trail_again() {
        let d = tempfile::tempdir().unwrap();
        let t = PlainTrail::open(d.path()).unwrap();
        for i in 0..6 {
            assert_eq!(t.emit(ev(i, "x")).unwrap().seq, i);
        }
        assert_eq!(
            t.list_runs(),
            1,
            "one listing to find the head, then the hint"
        );
        assert_eq!(
            t.verify_all().unwrap(),
            t.record(5).unwrap().map(|r| r.hash)
        );
    }

    #[test]
    fn a_stale_hint_loses_no_record() {
        let d = tempfile::tempdir().unwrap();
        let a = PlainTrail::open(d.path()).unwrap();
        let b = PlainTrail::open(d.path()).unwrap();
        assert_eq!(a.emit(ev(0, "a")).unwrap().seq, 0);
        // b writes three records; a's hint still says the head is 0.
        for i in 1..4 {
            assert_eq!(b.emit(ev(i, "b")).unwrap().seq, i);
        }
        // a's next append is not lost and does not overwrite: it lands after b's records.
        assert_eq!(a.emit(ev(4, "a")).unwrap().seq, 4);
        assert_eq!(a.emit(ev(5, "a")).unwrap().seq, 5);
        assert!(a.verify_all().unwrap().is_some());
        let who: Vec<_> = (0..6)
            .map(|i| a.record(i).unwrap().unwrap().body["writer"].clone())
            .collect();
        assert_eq!(who, ["a", "b", "b", "b", "a", "a"]);
    }

    #[test]
    fn emit_verify_and_reopen() {
        let d = tempfile::tempdir().unwrap();
        let t = PlainTrail::open(d.path()).unwrap();
        assert_eq!(t.head_seq().unwrap(), None);
        assert_eq!(t.verify_all().unwrap(), None);
        for i in 0..4 {
            assert_eq!(t.emit(ev(i, "x")).unwrap().seq, i);
        }
        let head = t.verify_all().unwrap();
        assert!(head.is_some());
        drop(t);
        let t = PlainTrail::open(d.path()).unwrap();
        assert_eq!(t.head_seq().unwrap(), Some(3));
        assert_eq!(t.emit(ev(4, "x")).unwrap().seq, 4);
        t.verify_all().unwrap();
    }

    #[test]
    fn a_second_writer_from_the_same_head_conflicts() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (
            PlainTrail::open(d.path()).unwrap(),
            PlainTrail::open(d.path()).unwrap(),
        );
        a.emit(ev(0, "a")).unwrap();
        let head = a.head_seq().unwrap();
        a.emit_after(head, ev(1, "a")).unwrap();
        assert_eq!(
            b.emit_after(head, ev(1, "b")),
            Err(Error::Conflict { seq: 1 })
        );
        assert_eq!(a.verify_all().unwrap(), b.verify_all().unwrap());
    }

    #[test]
    fn a_replaced_record_is_noticed_by_verify() {
        let d = tempfile::tempdir().unwrap();
        let t = PlainTrail::open(d.path()).unwrap();
        for i in 0..3 {
            t.emit(ev(i, "x")).unwrap();
        }
        let mut forged = t.record(1).unwrap().unwrap();
        forged.body = json!({"writer": "evil"});
        // overwrite the file directly, below the trail
        std::fs::write(
            d.path().join("rec").join(format!("{:020}", 1)),
            serde_json::to_vec(&forged).unwrap(),
        )
        .unwrap();
        assert_eq!(t.verify_all(), Err(Error::HashMismatch { seq: 1 }));
    }

    fn rec_path(d: &Path, seq: u64) -> std::path::PathBuf {
        d.join("rec").join(format!("{seq:020}"))
    }

    /// Open point (a): a half-written `rec/n` is an error to read, never skipped, and it blocks the
    /// next append from that head instead of letting the chain continue past it.
    #[test]
    fn a_torn_record_file_is_corrupt_and_blocks_the_append_after_it() {
        let d = tempfile::tempdir().unwrap();
        let t = PlainTrail::open(d.path()).unwrap();
        for i in 0..3 {
            t.emit(ev(i, "x")).unwrap();
        }
        let whole = std::fs::read(rec_path(d.path(), 2)).unwrap();
        std::fs::write(rec_path(d.path(), 2), &whole[..whole.len() / 2]).unwrap();
        assert!(matches!(t.record(2), Err(Error::Corrupt(_))));
        assert!(
            matches!(t.verify_all(), Err(Error::Corrupt(_))),
            "not skipped"
        );
        assert_eq!(
            t.head_seq().unwrap(),
            Some(2),
            "the torn file still counts as the head"
        );
        assert!(matches!(t.emit(ev(3, "x")), Err(Error::Corrupt(_))));
        assert_eq!(
            t.head_seq().unwrap(),
            Some(2),
            "nothing was appended after it"
        );
        // control: restoring the bytes makes the trail whole again
        std::fs::write(rec_path(d.path(), 2), &whole).unwrap();
        t.verify_all().unwrap();
        assert_eq!(t.emit(ev(3, "x")).unwrap().seq, 3);
    }

    /// Open point (b): a reader in one thread while another thread appends. Whatever the store does
    /// for a create in progress, the reader must see a whole trail or an error it can name, and
    /// every whole read must verify. Counts are printed, not asserted, because they depend on timing.
    #[test]
    fn a_reader_racing_a_writer_never_sees_a_wrong_chain() {
        let d = tempfile::tempdir().unwrap();
        drop(PlainTrail::open(d.path()).unwrap());
        let dir = d.path().to_path_buf();
        let writer = std::thread::spawn(move || {
            let t = PlainTrail::open(&dir).unwrap();
            for i in 0..150 {
                t.emit(ev(i, "w")).unwrap();
            }
        });
        let r = PlainTrail::open(d.path()).unwrap();
        let (mut whole, mut corrupt, mut other) = (0u32, 0u32, 0u32);
        while !writer.is_finished() {
            match r.verify_all() {
                Ok(_) => whole += 1,
                Err(Error::Corrupt(_)) => corrupt += 1,
                Err(_) => other += 1,
            }
        }
        writer.join().unwrap();
        eprintln!(
            "plain reader race: {whole} whole reads, {corrupt} torn reads, {other} other errors"
        );
        assert_eq!(
            other, 0,
            "a read that is not whole must be Corrupt, never a wrong chain"
        );
        r.verify_all().unwrap();
        assert_eq!(r.head_seq().unwrap(), Some(149));
    }

    /// Open point (a, durability): plain `fs` declares no more than process-level durability; the
    /// class a caller can demand is what decides whether a power cut can leave a torn file.
    #[test]
    fn the_store_is_opened_at_volatile_durability_and_a_machine_class_is_refused_or_not() {
        let d = tempfile::tempdir().unwrap();
        let caps = || {
            ["blob.read", "blob.list", "blob.create_exclusive"]
                .iter()
                .map(|c| CapabilityId::new(c.to_string()).unwrap())
                .collect::<Vec<_>>()
        };
        let volatile = ProviderNeeds::new(caps(), Durability::Volatile);
        assert!(registry::open_named("fs", &Endpoint::path(d.path()), &volatile).is_ok());
        let machine = ProviderNeeds::new(caps(), Durability::Machine);
        let outcome = registry::open_named("fs", &Endpoint::path(d.path()), &machine);
        eprintln!(
            "plain durability: fs at Machine class opens: {}",
            outcome.is_ok()
        );
        let durable = registry::open_named("fs-durable", &Endpoint::path(d.path()), &machine);
        eprintln!(
            "plain durability: fs-durable at Machine class opens: {}",
            durable.is_ok()
        );
        assert!(
            durable.is_ok(),
            "fs-durable is the store that declares the Machine class"
        );
    }

    /// Open point (d): the head is the highest `rec/` key, found by listing in pages of 1000. The page
    /// boundaries are where an off-by-one would hide; the cost is one list call per 1000 records.
    #[test]
    fn the_head_is_found_across_listing_page_boundaries() {
        let d = tempfile::tempdir().unwrap();
        let t = PlainTrail::open(d.path()).unwrap();
        let mut head = None;
        let mut elapsed = vec![];
        for n in 1..=2001u64 {
            let r = t.emit_after(head, ev(n, "x")).unwrap();
            head = Some(r.seq);
            if matches!(n, 999 | 1000 | 1001 | 2000 | 2001) {
                let start = std::time::Instant::now();
                assert_eq!(t.head_seq().unwrap(), Some(n - 1), "after {n} records");
                elapsed.push((n, start.elapsed()));
            }
        }
        eprintln!("plain head listing cost: {elapsed:?}");
        t.verify_all().unwrap();
    }

    #[test]
    fn child_plain_writer() {
        let (Some(dir), Ok(id)) = (std::env::var_os(DIR), std::env::var(ID)) else {
            return;
        };
        let t = PlainTrail::open(Path::new(&dir)).unwrap();
        let (mut won, mut lost) = (vec![], 0u64);
        while (won.len() as u64) < WINS {
            match t.emit(ev(won.len() as u64, &id)) {
                Ok(r) => won.push(r.seq),
                Err(Error::Conflict { .. }) => lost += 1,
                Err(e) => panic!("writer {id}: {e}"),
            }
        }
        println!("PL-WON {id} {won:?}");
        println!("PL-LOST {id} {lost}");
    }

    fn field<'a>(text: &'a str, tag: &str) -> &'a str {
        text.lines()
            .find_map(|l| l.find(tag).map(|i| &l[i + tag.len()..]))
            .unwrap_or_else(|| panic!("no {tag} line:\n{text}"))
    }

    #[test]
    fn two_processes_never_win_the_same_sequence_number() {
        let d = tempfile::tempdir().unwrap();
        drop(PlainTrail::open(d.path()).unwrap());
        let spawn = |id: &str| {
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "plain::tests::child_plain_writer",
                    "--exact",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(DIR, d.path())
                .env(ID, id)
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        };
        let (a, b) = (spawn("a"), spawn("b"));
        let (mut all, mut total, mut lost) = (BTreeSet::new(), 0usize, 0u64);
        for c in [a, b] {
            let out = c.wait_with_output().unwrap();
            assert!(out.status.success(), "a writer failed");
            let text = String::from_utf8(out.stdout).unwrap();
            let won = field(&text, "PL-WON ");
            let list = &won[won.find('[').unwrap() + 1..won.rfind(']').unwrap()];
            for s in list.split(',').map(|x| x.trim().parse::<u64>().unwrap()) {
                total += 1;
                all.insert(s);
            }
            lost += field(&text, "PL-LOST ")
                .rsplit(' ')
                .next()
                .unwrap()
                .parse::<u64>()
                .unwrap();
        }
        eprintln!("plain cross-process: {total} wins, {lost} lost races");
        assert_eq!(total as u64, 2 * WINS);
        assert_eq!(all.len(), total, "a sequence number was won twice");
        assert_eq!(all, (0..2 * WINS).collect::<BTreeSet<_>>(), "a gap");
        let t = PlainTrail::open(d.path()).unwrap();
        assert_eq!(t.head_seq().unwrap(), Some(2 * WINS - 1));
        t.verify_all().unwrap();
    }
}
