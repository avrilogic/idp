//! How often somebody may be wrong (docu/accounts.md, "Guessing"). A guess is
//! counted before it is checked, so that a hundred at once cannot slip
//! through together; what was no wrong guess is taken back.

use crate::kernel::{Duration, TenantId, Time, Uuid};

/// Wrong tries from one place at one account.
pub const HERE: i64 = 10;
pub const HERE_WINDOW: Duration = Duration::minutes(15);
/// Wrong tries from one network at all accounts together.
pub const NETWORK: i64 = 100;
pub const NETWORK_WINDOW: Duration = Duration::hours(1);
/// Wrong tries through one program, whatever it says about where they come
/// from. Then nobody can type a password there (T19).
pub const PROGRAM: i64 = 100;
pub const PROGRAM_WINDOW: Duration = Duration::hours(1);
/// Wrong tries at one account in a row, after which its password rests.
pub const IN_A_ROW: i64 = 100;

/// One try of a password.
#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub tenant: TenantId,
    pub id: Uuid,
    /// Who guesses at what, as a hash: what was typed and the network (for a
    /// code: the account and the network), or account and browser if this
    /// browser was signed in to it before.
    pub who: Vec<u8>,
    pub network: String,
    pub account: Option<Uuid>,
    /// The browser, if the account knows it. It then has a count of its own,
    /// so that strangers cannot lock the owner out.
    pub known_browser: Option<Vec<u8>>,
    /// The program in which it was typed, if not here.
    pub program: Option<String>,
    pub at: Time,
}

/// How many wrong tries there are, this one included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub here: i64,
    /// From this network, in the same place: in the same program, or here.
    pub network: i64,
    pub in_a_row: i64,
    /// Through the same program.
    pub program: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Check,
    /// Too many lately: not even looked at, and said so.
    Wait,
    /// The password counts no more until a reset or an admin. A stranger gets
    /// the answer of a wrong one.
    Rests,
}

impl Tally {
    pub(super) fn verdict(&self) -> Verdict {
        if self.here > HERE || self.network > NETWORK {
            Verdict::Wait
        } else if self.in_a_row > IN_A_ROW {
            Verdict::Rests
        } else {
            Verdict::Check
        }
    }

    /// Whether nobody can type a password in this program for now.
    pub(super) fn pauses(&self) -> bool {
        self.program > PROGRAM
    }

    /// Whether this one, being wrong, is the one that begins the pause.
    pub(super) fn is_last_there(&self) -> bool {
        self.program == PROGRAM
    }

    /// Whether this one, being wrong, is the one that lets the password rest.
    pub(super) fn is_last(&self) -> bool {
        self.in_a_row == IN_A_ROW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts() {
        use Verdict::{Check, Rests, Wait};
        for (here, network, in_a_row, expected) in [
            (1, 1, 0, Check),
            (10, 100, 100, Check),
            (11, 11, 11, Wait),
            (1, 101, 1, Wait),
            (1, 1, 101, Rests),
            (11, 1, 101, Wait),
        ] {
            let t = Tally {
                here,
                network,
                in_a_row,
                program: 0,
            };
            assert_eq!(t.verdict(), expected, "{t:?}");
            assert_eq!(t.is_last(), in_a_row == 100);
        }
    }
}
