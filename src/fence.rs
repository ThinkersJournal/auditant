// SPDX-License-Identifier: MIT OR Apache-2.0

//! ROADMAP row 11, design spike (test-only; ships nothing public): what the fencing-token check
//! would be, tested against a fake lease so the rule is fixed before a multi-process user exists.
//!
//! The rule: a head carries the highest fencing `epoch` that has written to it. A write made under
//! token `t` is accepted when `t >= epoch` and then sets the epoch to `t`; a token below the epoch
//! belongs to a holder that lost its lease, and is refused even if its expected head still matches
//! (for example after a pause). PersistAnt's `Lease::token` is strictly greater for each later
//! holder of one key (`lock.fencing`), which is what makes this rule sound. It is NOT wired in: the
//! stored head has no `epoch` field and `SqliteTrail` takes no lease (docs/OPEN-ROWS.md).

/// Why a fenced write was refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The writer's token is below the head's epoch: a later holder has written.
    StaleToken { token: u64, epoch: u64 },
}

/// The check, as a pure function: the new epoch if the write may go ahead.
pub(crate) fn admit(head_epoch: u64, token: u64) -> Result<u64, Refused> {
    if token < head_epoch {
        Err(Refused::StaleToken {
            token,
            epoch: head_epoch,
        })
    } else {
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake lease: each `acquire` hands out a strictly greater token (the `lock.fencing` guarantee).
    struct FakeLease(u64);
    impl FakeLease {
        fn acquire(&mut self) -> u64 {
            self.0 += 1;
            self.0
        }
    }

    #[test]
    fn a_later_holder_fences_out_an_earlier_one() {
        let mut lease = FakeLease(0);
        let a = lease.acquire();
        let epoch = admit(0, a).unwrap();
        let b = lease.acquire(); // a paused, its lease expired, b took over
        let epoch = admit(epoch, b).unwrap();
        // a wakes up with its old token; the expected head would still match, the epoch does not
        assert_eq!(
            admit(epoch, a),
            Err(Refused::StaleToken { token: a, epoch: b })
        );
        // the current holder keeps writing under the same token
        assert_eq!(admit(epoch, b), Ok(b));
    }

    #[test]
    fn control_without_the_check_the_stale_writer_gets_in() {
        // The known-bad control: a head that ignores tokens admits the stale holder.
        let ignore = |_epoch: u64, token: u64| -> Result<u64, Refused> { Ok(token) };
        assert!(ignore(2, 1).is_ok());
        assert!(admit(2, 1).is_err());
    }

    #[test]
    fn a_fresh_head_admits_any_token_and_the_epoch_never_goes_down() {
        assert_eq!(admit(0, 5), Ok(5));
        assert_eq!(admit(5, 5), Ok(5));
        assert!(admit(5, 4).is_err());
    }
}
