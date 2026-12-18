// SPDX-License-Identifier: MIT OR Apache-2.0
//! ROADMAP row 12, plain-file trail: an "unblock detector". The trail's single-writer guard needs
//! `kv.compare_and_swap`; PersistAnt's plain-file store (`fs`) is a blob store and refuses it. This
//! test records that refusal. When a PersistAnt release lets `fs` offer compare-and-swap it FAILS,
//! which is the signal that a plain-file trail can be built (docs/OPEN-ROWS.md).
use persistant::blocking::registry;
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::registry::Endpoint;

fn needs(caps: &[&str]) -> ProviderNeeds {
    ProviderNeeds::new(
        caps.iter()
            .map(|c| CapabilityId::new(*c).expect("literal capability id"))
            .collect(),
        Durability::Volatile,
    )
}

#[test]
fn plain_files_still_refuse_compare_and_swap() {
    let dir = tempfile::tempdir().unwrap();
    let ep = Endpoint::path(dir.path());
    // Positive controls: the same call shape opens sqlite with CAS, and opens fs with get only,
    // so a refusal below is about compare-and-swap and not about the endpoint or the call.
    let db = tempfile::tempdir().unwrap();
    let sqlite = Endpoint::path(db.path().join("t.db"));
    assert!(
        registry::open_named(
            "sqlite",
            &sqlite,
            &needs(&["kv.get", "kv.compare_and_swap"])
        )
        .is_ok()
    );
    assert!(registry::open_named("fs", &ep, &needs(&["kv.get"])).is_ok());
    // The blocker.
    let r = registry::open_named("fs", &ep, &needs(&["kv.get", "kv.compare_and_swap"]));
    assert!(
        r.is_err(),
        "fs now offers kv.compare_and_swap: build the plain-file trail (docs/OPEN-ROWS.md)"
    );
}
