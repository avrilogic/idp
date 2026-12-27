use super::{Account, Vouched};
use crate::kernel::{Duration, Kind, Result, TenantId, Time, Uuid, refusal};

/// How long signing in may take: finding the phone takes a while.
pub const ATTEMPT_LENGTH: Duration = Duration::minutes(15);

/// Somebody is signing in. It lives on the server and belongs to the browser
/// that began it, so nobody can finish the attempt of another.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempt {
    pub tenant: TenantId,
    pub id: Uuid,
    /// The hash of the browser's cookie; for a new passkey, that of the
    /// session.
    pub browser: Vec<u8>,
    pub expires_at: Time,
    /// The first step, if it was right. A protected account needs more.
    pub first: Option<First>,
    /// What a passkey was asked last.
    pub challenge: Option<Challenge>,
    /// What this is for, if not for signing in.
    pub act: Option<Act>,
}

/// The password was right, or another service said who it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct First {
    pub account: Uuid,
    pub at: Time,
    /// The link it came by, if it was not the password.
    pub link: Option<Uuid>,
}

/// One thing that an administrator wants to do, and has to confirm for itself
/// (FR-022).
#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    /// The hash of the whole call: a confirmation for one act is worth nothing
    /// for another.
    pub what: Vec<u8>,
    pub proved: bool,
}

/// A question to somebody else: what the answer is checked against. It stays
/// on the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Challenge {
    /// Who are you?
    SignIn(String),
    /// Make a new passkey.
    New(String),
    /// Another service was asked who sits at the browser.
    Upstream(String),
    /// It said so, but that person has no account here yet.
    Newcomer(Vouched),
}

impl Attempt {
    pub(super) fn new(tenant: TenantId, id: Uuid, browser: Vec<u8>, now: Time) -> Attempt {
        Attempt {
            tenant,
            id,
            browser,
            expires_at: now + ATTEMPT_LENGTH,
            first: None,
            challenge: None,
            act: None,
        }
    }

    /// Whether the first step still counts: the password is the same, the link
    /// is still there.
    pub(super) fn first_counts(&self, a: &Account) -> bool {
        let a = a.data();
        let Some(first) = self.first.filter(|f| f.account == a.id) else {
            return false;
        };
        match first.link {
            Some(link) => a.links.iter().any(|l| l.id == link),
            None => {
                let set = a.password.as_ref().and(a.password_set_at);
                set.is_some_and(|set| set <= first.at)
            }
        }
    }

    /// Refuses a step that comes from another browser or too late.
    pub(super) fn check(&self, browser: &[u8], now: Time) -> Result<()> {
        if self.browser != browser || now >= self.expires_at {
            return Err(over());
        }
        Ok(())
    }
}

/// The page starts a new attempt when it reads this kind of refusal.
pub(super) fn over() -> crate::kernel::Error {
    refusal(
        Kind::Conflict,
        "this sign-in took too long or was finished elsewhere; please try again",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belongs_to_one_browser_for_a_while() {
        let now = Time::UNIX_EPOCH;
        let a = Attempt::new(TenantId(Uuid::nil()), Uuid::nil(), b"mine".into(), now);
        assert!(a.check(b"mine", now).is_ok());
        assert!(a.check(b"other", now).is_err());
        assert!(a.check(b"mine", now + ATTEMPT_LENGTH).is_err());
    }

    /// Whoever had the old password does not get in with its second half.
    #[test]
    fn a_new_password_ends_the_step_of_the_old_one() {
        let mut account = super::super::model::tests::account();
        let (id, start) = (account.data().id, Time::UNIX_EPOCH);
        let mut a = Attempt::new(TenantId(Uuid::nil()), Uuid::nil(), vec![], start);
        assert!(!a.first_counts(&account), "nothing typed yet");
        let mut first = First {
            account: Uuid::nil(),
            at: start,
            link: None,
        };
        a.first = Some(first);
        assert!(!a.first_counts(&account), "of somebody else");
        first.account = id;
        a.first = Some(first);
        assert!(a.first_counts(&account));
        let later = start + Duration::SECOND;
        account.set_password("new".into(), id, later).unwrap();
        assert!(!a.first_counts(&account));
        first.link = Some(id);
        a.first = Some(first);
        assert!(!a.first_counts(&account), "the link is gone");
    }
}
