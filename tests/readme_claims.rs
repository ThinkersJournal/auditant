// SPDX-License-Identifier: MIT OR Apache-2.0

//! One test for each README claim that had none (the whole-README claims-vs-tests pass).

use auditant::{Checkpoint, Error, Event, MemTrail, SqliteTrail, typed_event};
use persistant::blocking::registry as blocking;
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::kv::Lease;
use persistant::registry::{self, Endpoint};
use redactant::{Context, Redact, Secret};
use serde_json::json;
use std::fmt::Debug;
use std::path::Path;
use std::time::Duration;

fn ev(n: u64) -> Event {
    Event {
        time: format!("2026-12-24T00:00:{n:02}Z"),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"n": n}),
    }
}

fn root(p: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(p)
}

#[test]
fn the_manifest_says_edition_2024_and_rust_1_95() {
    let m = std::fs::read_to_string(root("Cargo.toml")).unwrap();
    assert!(m.contains("edition = \"2024\""));
    assert!(m.contains("rust-version = \"1.95\""));
    // Control: the same read does not find an edition that is not there.
    assert!(!m.contains("edition = \"2021\""));
}

#[test]
fn the_files_the_readme_points_to_exist() {
    for f in ["docs/UPGRADING.md", "docs/DESIGN.md", "ROADMAP.md"] {
        assert!(root(f).is_file(), "{f}");
    }
    assert!(!root("docs/NOT-A-FILE.md").is_file());
}

#[test]
fn the_readme_derive_claims_hold_for_error_and_checkpoint() {
    fn error_traits<T: Debug + Clone + PartialEq + std::error::Error + Send + Sync>() {}
    fn checkpoint_traits<
        T: Debug + Clone + PartialEq + Eq + serde::Serialize + serde::de::DeserializeOwned,
    >() {
    }
    error_traits::<Error>();
    checkpoint_traits::<Checkpoint>();
}

#[test]
fn a_lost_race_on_an_empty_trail_names_sequence_zero() {
    let dir = tempfile::tempdir().unwrap();
    let t = SqliteTrail::open(&dir.path().join("t.db")).unwrap();
    assert!(t.head().unwrap().is_none());
    // Both writers believe the trail is empty; the first append wins.
    t.emit_after(None, ev(0)).unwrap();
    assert_eq!(
        t.emit_after(None, ev(1)).unwrap_err(),
        Error::Conflict { seq: 0 }
    );
}

#[test]
fn a_hand_built_event_body_is_stored_as_given() {
    let mut t = MemTrail::default();
    let body = json!({"password": "hunter2", "n": 1});
    t.emit(Event {
        body: body.clone(),
        ..ev(0)
    })
    .unwrap();
    assert_eq!(t.records[0].body, body);
}

#[derive(Redact)]
struct Login {
    #[redact(keep)]
    role: String,
    #[redact]
    note: String,
    password: Secret<String>,
}

#[test]
fn a_redact_field_and_a_secret_are_stored_only_as_redacted() {
    let login = Login {
        role: "admin".into(),
        note: "private note".into(),
        password: Secret::new("hunter2".into()),
    };
    let e = typed_event("2026-12-24T00:00:00Z", &login, &Context::without_key()).unwrap();
    assert_eq!(e.body["fields"]["note"], json!({"d": "redacted"}));
    assert_eq!(e.body["fields"]["password"], json!({"d": "redacted"}));
    assert_eq!(e.body["fields"]["role"]["d"], "kept");
}

#[test]
fn every_example_asserts_its_result() {
    let mut n = 0;
    for entry in std::fs::read_dir(root("examples")).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().is_some_and(|e| e == "rs") {
            n += 1;
            let src = std::fs::read_to_string(&p).unwrap();
            assert!(src.contains("assert"), "{} has no assert", p.display());
        }
    }
    assert_eq!(n, 7, "the README lists seven examples");
}

const LEASE: [&str; 5] = [
    "kv.get",
    "kv.put_if_absent",
    "kv.compare_and_swap",
    "lock.lease",
    "lock.fencing",
];

fn needs(caps: &[&str]) -> ProviderNeeds {
    ProviderNeeds::new(
        caps.iter()
            .map(|c| CapabilityId::new(*c).expect("literal capability id"))
            .collect(),
        Durability::Process,
    )
}

#[test]
fn a_plain_file_store_is_refused_when_the_lease_handle_is_opened() {
    let db = tempfile::tempdir().unwrap();
    // Control: SQLite opens with the same needs.
    assert!(
        blocking::open_named(
            "sqlite",
            &Endpoint::path(db.path().join("t.db")),
            &needs(&LEASE)
        )
        .is_ok()
    );
    let dir = tempfile::tempdir().unwrap();
    // Control: the plain-file store opens with a read-only need.
    assert!(blocking::open_named("fs", &Endpoint::path(dir.path()), &needs(&["kv.get"])).is_ok());
    assert!(blocking::open_named("fs", &Endpoint::path(dir.path()), &needs(&LEASE)).is_err());
}

#[test]
fn renewing_a_held_lease_returns_true_and_keeps_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let h = registry::open_named("sqlite", &Endpoint::path(&path), &needs(&LEASE))
            .await
            .unwrap();
        let ttl = Duration::from_secs(30);
        let l = Lease::acquire(h.kv(), "k", "w1", ttl)
            .await
            .unwrap()
            .unwrap();
        let token = l.token();
        assert!(l.renew(ttl).await.unwrap());
        assert_eq!(l.token(), token);
        // Control: another owner cannot take a lease that is held.
        assert!(
            Lease::acquire(h.kv(), "k", "w2", ttl)
                .await
                .unwrap()
                .is_none()
        );
    });
}

fn hex(b: [u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// The vectors below are from the BLAKE3 team's published test_vectors.json
// (https://github.com/BLAKE3-team/BLAKE3, test_vectors/test_vectors.json): `derive_key` with the
// context string "BLAKE3 2019-12-27 16:29:52 test vectors context" and an input of N bytes counting 0, 1, 2, ... (so N = 1 is the byte 0).
#[test]
fn the_blake3_primitive_matches_the_published_derive_key_vectors() {
    let ctx = "BLAKE3 2019-12-27 16:29:52 test vectors context";
    assert_eq!(
        hex(blake3::derive_key(ctx, &[])),
        "2cc39783c223154fea8dfb7c1b1660f2ac2dcbd1c1de8277b0b0dd39b7e50d7d"
    );
    assert_eq!(
        hex(blake3::derive_key(ctx, &[0])),
        "b3e2e340a117a499c6cf2398a19ee0d29cca2bb7404c73063382693bf66cb06c"
    );
    // Control: a different context gives a different key.
    assert_ne!(
        hex(blake3::derive_key("other", &[])),
        "2cc39783c223154fea8dfb7c1b1660f2ac2dcbd1c1de8277b0b0dd39b7e50d7d"
    );
}

#[test]
fn a_record_hash_is_blake3_derive_key_over_prev_and_the_canonical_record() {
    let mut t = MemTrail::default();
    let r = t.emit(ev(0)).unwrap();
    let mut v = serde_json::to_value(&r).unwrap();
    v.as_object_mut().unwrap().remove("hash");
    let canon = serde_json_canonicalizer::to_vec(&v).unwrap();
    let mut input = r.prev.as_bytes().to_vec();
    input.extend_from_slice(&canon);
    let want = hex(blake3::derive_key(
        "auditant 2026-11 record chain v1",
        &input,
    ));
    assert_eq!(r.hash, want);
}
