use super::{Problem, problem};
use crate::kernel::{Duration, TenantId, Time, Uuid};

/// How long a code can be redeemed.
pub(super) const CODE_LENGTH: Duration = Duration::seconds(60);
/// How long a used one is remembered, to notice a second use.
pub const CODE_KEPT: Duration = Duration::hours(1);
/// How long an access token opens the person's data.
pub const TOKEN_LENGTH: Duration = Duration::minutes(10);
/// How long somebody is signed in at a program at most.
pub(super) const SERVICE_SESSION_LENGTH: Duration = Duration::days(30);

/// Somebody is signed in at a program. It belongs to the session of the
/// browser at idp: when that one ends, this row and everything below it is
/// gone in the same transaction.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceSession {
    pub tenant: TenantId,
    /// The `sid` of the tokens.
    pub id: Uuid,
    pub session: Uuid,
    pub account: Uuid,
    pub client: String,
    /// Whether the program has redeemed the code; until then it is an offer.
    pub live: bool,
    pub acr: String,
    pub amr: Vec<String>,
    pub signed_in_at: Time,
    pub created_at: Time,
    pub expires_at: Time,
}

/// Where somebody is signed in: a program, below one browser. They may have
/// signed in there several times; it is shown and ended as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    /// The session of the browser.
    pub session: Uuid,
    pub client: String,
    /// What the program is called.
    pub name: String,
    pub icon: String,
    /// When they last signed in there.
    pub at: Time,
}

/// A program that asks for events, and has not said yet that it knows that
/// somebody is signed out there.
#[derive(Clone, Debug, PartialEq)]
pub struct Unheard {
    pub name: String,
    /// When it asked last.
    pub asked_at: Time,
}

impl Unheard {
    /// Since when nothing is heard of it, if it is not there.
    pub fn silent_since(&self, now: Time) -> Option<Time> {
        // Longer than a question waits.
        (now - self.asked_at > Duration::minutes(2)).then_some(self.asked_at)
    }
}

/// What the browser carries to the program. Only its hash is stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub hash: Vec<u8>,
    pub redirect: String,
    pub challenge: Option<String>,
    pub nonce: Option<String>,
    pub scopes: Vec<String>,
    /// What the person agreed to, if they did not only sign in.
    pub purpose: Option<String>,
    pub expires_at: Time,
    pub used: bool,
}

impl Code {
    /// Whether the program that shows this code may have the tokens. `shown`
    /// is the hash of its PKCE verifier.
    pub(super) fn check(
        &self,
        redirect: Option<&str>,
        shown: Option<&str>,
        now: Time,
    ) -> Result<(), Problem> {
        let no = |text| Err(problem("invalid_grant", text));
        if now >= self.expires_at {
            return no("the code is over");
        }
        if redirect != Some(self.redirect.as_str()) {
            return no("redirect_uri is not the one of the request");
        }
        // Also if there is one of the two only: somebody took it out on the way.
        if self.challenge.as_deref() != shown {
            return no("code_verifier does not fit");
        }
        Ok(())
    }
}

/// Lets a program read who is signed in. Only its hash is stored.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessToken {
    pub hash: Vec<u8>,
    pub scopes: Vec<String>,
    pub expires_at: Time,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let now = Time::UNIX_EPOCH;
        let code = |challenge: Option<&str>| Code {
            hash: vec![],
            redirect: "https://a.test/cb".into(),
            challenge: challenge.map(str::to_owned),
            nonce: None,
            scopes: vec![],
            purpose: None,
            expires_at: now + CODE_LENGTH,
            used: false,
        };
        let here = Some("https://a.test/cb");
        let (last, late) = (now + Duration::seconds(59), now + CODE_LENGTH);
        for (challenge, redirect, shown, when, good) in [
            (Some("c"), here, Some("c"), last, true),
            (Some("c"), here, Some("c"), late, false),
            (Some("c"), here, Some("d"), now, false),
            (Some("c"), here, None, now, false),
            (Some("c"), None, Some("c"), now, false),
            (Some("c"), Some("https://a.test/cb/"), Some("c"), now, false),
            (None, here, None, now, true),
            (None, here, Some("c"), now, false),
        ] {
            let checked = code(challenge).check(redirect, shown, when);
            assert_eq!(
                checked.is_ok(),
                good,
                "{challenge:?} {redirect:?} {shown:?}"
            );
        }
    }
}
