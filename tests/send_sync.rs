// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which public types can cross threads (`Send`) and be shared between them (`Sync`): checked by
//! the compiler, so the README's statement cannot drift. The `compile_fail` doctest on
//! `SqliteTrail` shows the same check refuses a type that holds an `Rc`.
use auditant::*;

fn send<T: Send>() {}
fn sync<T: Sync>() {}

#[test]
fn the_trails_can_move_to_and_be_shared_between_threads() {
    send::<MemTrail>();
    sync::<MemTrail>();
    send::<SqliteTrail>();
    sync::<SqliteTrail>();
}

#[test]
fn the_data_types_can_cross_threads() {
    send::<Record>();
    sync::<Record>();
    send::<Event>();
    sync::<Event>();
    send::<Head>();
    sync::<Head>();
    send::<Checkpoint>();
    sync::<Checkpoint>();
    send::<Segment>();
    sync::<Segment>();
    send::<Error>();
    sync::<Error>();
}
