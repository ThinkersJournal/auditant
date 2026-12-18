// SPDX-License-Identifier: MIT OR Apache-2.0
//! A dynamic (map-fed) event: the fields are chosen at run time and each one names its disposition.
//!
//! Run: `cargo run --example dynamic_event`.
use auditant::{DynamicEvent, MemTrail, verify};
use redactant::{Context, FingerprintKey};

fn main() {
    // A fingerprint needs a key; without one the field is recorded as redacted (fails closed).
    let key = FingerprintKey::new(&[7u8; 32]).unwrap();
    let cx = Context::with_key(&key).with_key_id("k1");

    let fields = [("role", "admin"), ("email", "a@example.invalid")];
    let mut ev = DynamicEvent::new("login/1", &cx);
    for (name, value) in fields {
        // `keep` stores the value as given, so only the role is kept; the email is fingerprinted.
        ev = if name == "role" {
            ev.keep(name, value)
        } else {
            ev.fingerprint(name, value.as_bytes())
        };
    }
    let ev = ev.redact("password").build("2026-12-18T00:00:00Z").unwrap();

    let mut trail = MemTrail::default();
    trail.emit(ev).unwrap();
    verify(&trail.records).unwrap();
    println!("{}", trail.records[0].body);
    assert!(
        !trail.records[0]
            .body
            .to_string()
            .contains("example.invalid")
    );
}
