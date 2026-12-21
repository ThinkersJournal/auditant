// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Error` is `#[non_exhaustive]`: a match in another crate (an integration test is one) needs a
//! wildcard arm. This file is that downstream code; the `compile_fail` doctest on `Error` shows the
//! match without the wildcard is refused.
use auditant::Error;

fn describe(e: &Error) -> &'static str {
    match e {
        Error::Conflict { .. } => "lost a race: read the head and retry",
        Error::StaleToken { .. } => "token superseded: take the lease again",
        _ => "something else",
    }
}

#[test]
fn a_downstream_match_with_a_wildcard_compiles_and_runs() {
    assert!(describe(&Error::Conflict { seq: 1 }).contains("retry"));
    assert!(
        describe(&Error::StaleToken {
            seq: 1,
            token: 1,
            epoch: 2
        })
        .contains("lease")
    );
    assert_eq!(describe(&Error::BadSignature), "something else");
}
