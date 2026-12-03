//! 0.1.5 (yanked): 2^53 and 2^53 + 1 have one canonical form, so editing one into the other passed
//! `verify`. Uses only the 0.1.5 API, so this file also runs, and fails, on commit 3816149.
use auditant::*;
use serde_json::json;

/// Store `stored`, edit it to `edited`: either the append is refused or `verify` must fail.
fn edit_is_not_silent(stored: u64, edited: u64) {
    let mut t = MemTrail::default();
    let appended = t
        .emit(Event {
            time: "2026-12-03T00:00:00Z".into(),
            schema: "t/1".into(),
            key_id: None,
            body: json!({"n": stored}),
        })
        .map(|_| ());
    if let Err(e) = appended {
        println!("{stored}: append refused: {e}");
        return;
    }
    assert!(verify(&t.records).is_ok(), "unedited trail verifies");
    t.records[0].body["n"] = json!(edited);
    let got = verify(&t.records);
    assert!(
        got.is_err(),
        "verify PASSED on the edit {stored} -> {edited}: {got:?}"
    );
}

#[test]
fn edit_from_2_pow_53_to_2_pow_53_plus_1_is_not_silent() {
    edit_is_not_silent(1 << 53, (1 << 53) + 1);
}

/// Control: inside the exact range the same kind of edit is caught, before and after the fix.
#[test]
fn control_edit_inside_the_exact_range_is_detected() {
    edit_is_not_silent((1 << 53) - 2, (1 << 53) - 1);
}
