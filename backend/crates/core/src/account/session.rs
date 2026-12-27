use super::{Method, Strength};
use crate::kernel::{Duration, TenantId, Time, Uuid};

/// How long a browser stays signed in at most.
pub const SESSION_LENGTH: Duration = Duration::days(30);
/// How long it may stay away.
pub const SESSION_UNUSED: Duration = Duration::days(14);

/// A signed-in browser. Only the hash of its token is stored. A session that
/// has ended is deleted; the audit log remembers it.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub tenant: TenantId,
    pub id: Uuid,
    pub account: Uuid,
    pub token_hash: Vec<u8>,
    pub created_at: Time,
    pub used_at: Time,
    pub expires_at: Time,
    /// When the person last proved who they are. Later than `created_at` if they
    /// did it again in the same browser.
    pub signed_in_at: Time,
    /// With what they did.
    pub methods: Vec<Method>,
    /// What the browser calls itself, and where it was last seen.
    pub browser: String,
    pub address: String,
    /// The program in which the password was typed. Then nobody has the token,
    /// and the session is good for this program alone.
    pub only_for: Option<String>,
}

impl Session {
    pub fn alive(&self, now: Time) -> bool {
        // Nobody notes the use of one that is for a program.
        let left = self.only_for.is_none() && now >= self.used_at + SESSION_UNUSED;
        now < self.expires_at && !left
    }

    pub fn strength(&self) -> Strength {
        Strength::of(&self.methods)
    }

    /// Whether the last use is worth noting again: once a minute is enough.
    pub(super) fn stale(&self, now: Time) -> bool {
        now - self.used_at >= Duration::MINUTE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_ends_by_itself() {
        let start = Time::UNIX_EPOCH;
        let s = |used: Duration| Session {
            tenant: TenantId(Uuid::nil()),
            id: Uuid::nil(),
            account: Uuid::nil(),
            token_hash: vec![],
            created_at: start,
            used_at: start + used,
            expires_at: start + SESSION_LENGTH,
            signed_in_at: start,
            methods: vec![Method::Password],
            browser: String::new(),
            address: String::new(),
            only_for: None,
        };
        let second = Duration::SECOND;
        assert!(s(Duration::ZERO).alive(start + SESSION_UNUSED - second));
        assert!(!s(Duration::ZERO).alive(start + SESSION_UNUSED));
        let typed = Session {
            only_for: Some("wiki".into()),
            ..s(Duration::ZERO)
        };
        assert!(typed.alive(start + SESSION_UNUSED));
        assert!(!typed.alive(start + SESSION_LENGTH));
        let used = s(Duration::days(29));
        assert!(used.alive(start + SESSION_LENGTH - second));
        assert!(!used.alive(start + SESSION_LENGTH), "used or not");
        assert!(!s(Duration::ZERO).stale(start + Duration::seconds(59)));
        assert!(s(Duration::ZERO).stale(start + Duration::MINUTE));
    }
}
