// SPDX-License-Identifier: MIT OR Apache-2.0
//! ROADMAP row 12, plain-file trail, first evidence (docs/OPEN-ROWS.md): the writer guard of a
//! plain-file trail would be "create `rec/<seq>` exclusively; whoever creates it wins". This tests
//! that on PersistAnt's `fs` blob store across two OS processes: both race to create the same
//! `KEYS` keys; for every key exactly one process must win. It builds no trail.
use persistant::blocking::registry;
use persistant::capability::{CapabilityId, choose::Durability, provider::ProviderNeeds};
use persistant::registry::Endpoint;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

const KEYS: u64 = 200;
const DIR: &str = "AUDITANT_CE_DIR";
const ID: &str = "AUDITANT_CE_ID";

fn needs() -> ProviderNeeds {
    ProviderNeeds::new(
        vec![CapabilityId::new("blob.create_exclusive".to_string()).expect("literal id")],
        Durability::Volatile,
    )
}

#[test]
fn child_creator() {
    let (Some(dir), Ok(id)) = (std::env::var_os(DIR), std::env::var(ID)) else {
        return; // not started by the parent
    };
    let kv = registry::open_named("fs", &Endpoint::path(Path::new(&dir)), &needs()).unwrap();
    let blob = kv.blob().expect("fs offers a blob handle");
    let mut won = vec![];
    for i in 0..KEYS {
        if blob
            .create_exclusive(&format!("rec/{i:020}"), id.clone().into_bytes())
            .unwrap()
        {
            won.push(i);
        }
    }
    println!("CE-WON {id} {won:?}");
}

fn spawn(dir: &Path, id: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "child_creator",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(DIR, dir)
        .env(ID, id)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn exactly_one_of_two_processes_creates_each_key() {
    let dir = tempfile::tempdir().unwrap();
    // Control: the store itself must say a second create of the same key is refused.
    {
        let kv = registry::open_named("fs", &Endpoint::path(dir.path()), &needs()).unwrap();
        let b = kv.blob().unwrap();
        assert!(b.create_exclusive("control", b"1".to_vec()).unwrap());
        assert!(!b.create_exclusive("control", b"2".to_vec()).unwrap());
    }
    let (a, b) = (spawn(dir.path(), "a"), spawn(dir.path(), "b"));
    let mut sets = vec![];
    for child in [a, b] {
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        let line = text
            .lines()
            .find_map(|l| l.find("CE-WON ").map(|i| &l[i..]))
            .unwrap_or_else(|| panic!("no CE-WON line:\n{text}"));
        let list = &line[line.find('[').unwrap() + 1..line.rfind(']').unwrap()];
        let set: BTreeSet<u64> = list
            .split(',')
            .filter(|x| !x.trim().is_empty())
            .map(|x| x.trim().parse().unwrap())
            .collect();
        sets.push(set);
    }
    eprintln!("wins: a {}, b {}", sets[0].len(), sets[1].len());
    assert!(sets[0].is_disjoint(&sets[1]), "a key was created twice");
    let all: BTreeSet<u64> = sets[0].union(&sets[1]).copied().collect();
    assert_eq!(
        all,
        (0..KEYS).collect::<BTreeSet<_>>(),
        "a key was created by nobody"
    );
}
