// SPDX-License-Identifier: MIT OR Apache-2.0
//! A typed event: the record body is built from a RedactAnt `#[derive(Redact)]` value, so a secret
//! field is recorded as redacted and a `keep` field is stored.
//!
//! Run: `cargo run --example typed_event`.
use auditant::{MemTrail, typed_event, verify};
use redactant::{Context, Redact, Secret};

#[derive(Redact)]
struct Login {
    #[redact(keep)]
    role: String,
    password: Secret<String>,
}

fn main() {
    let login = Login {
        role: "admin".into(),
        password: Secret::new("hunter2".into()),
    };
    let mut trail = MemTrail::default();
    trail
        .emit(typed_event("2026-12-18T00:00:00Z", &login, &Context::without_key()).unwrap())
        .unwrap();
    verify(&trail.records).unwrap();

    let body = trail.records[0].body.to_string();
    println!("{body}");
    assert!(body.contains("admin"));
    assert!(!body.contains("hunter2"));
}
