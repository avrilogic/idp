//! With what somebody proves who they are (docu/accounts.md, "Ways to sign in").

use crate::kernel::{Duration, Time, Uuid};

/// How many codes for the drawer an account gets.
pub const RECOVERY_CODES: usize = 10;
/// How long a proof is enough for what matters.
pub const PROOF_LENGTH: Duration = Duration::minutes(15);
pub(super) const MAX_PASSKEYS: usize = 20;
pub(super) const MAX_LINKS: usize = 5;

/// What somebody signed in with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Password,
    /// A code from the authenticator app.
    App,
    /// One of the codes for the day the phone is gone.
    Recovery,
    Passkey,
    /// Another service said who it is, e.g. Google.
    Upstream,
    /// A link that somebody made on the machine.
    Emergency,
}

impl Method {
    pub fn word(self) -> &'static str {
        match self {
            Method::Password => "password",
            Method::App => "app",
            Method::Recovery => "recovery",
            Method::Passkey => "passkey",
            Method::Upstream => "upstream",
            Method::Emergency => "emergency",
        }
    }
}

/// How strong a proof is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    /// One factor.
    One,
    /// Two, but a fake page could ask for both.
    Two,
    /// A passkey: it answers no page but the right one.
    Passkey,
}

impl Strength {
    pub fn of(methods: &[Method]) -> Strength {
        if methods.contains(&Method::Passkey) {
            Strength::Passkey
        } else if methods.contains(&Method::App) || methods.contains(&Method::Recovery) {
            // A code never counts alone: before it came a password, or the
            // session that the person confirms.
            Strength::Two
        } else {
            Strength::One
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Passkey {
    pub id: Uuid,
    /// The device's own name for it.
    pub credential_id: Vec<u8>,
    /// Public key, counter and so on, in the words of whoever checks it.
    pub credential: String,
    pub name: String,
    pub created_at: Time,
    pub used_at: Option<Time>,
}

/// An account at another service that opens this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub id: Uuid,
    pub upstream: Uuid,
    /// Who it is there. It never changes, unlike an address.
    pub subject: String,
    /// What to call it: the address there.
    pub shown: String,
    pub created_at: Time,
}

/// The authenticator app: both sides know the seed.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub seed: Vec<u8>,
    pub added_at: Time,
    /// Which code counted last, by its time. It and older ones count no more.
    pub last_step: i64,
}

/// What somebody types after the password.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Typed {
    App(String),
    Recovery(String),
}

/// Reads what was typed: six digits are from the app. Recovery codes have no
/// letters that look like digits, so those typed by mistake are read right.
pub(super) fn read_code(typed: &str) -> Typed {
    let code: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        return Typed::App(code);
    }
    let plain = |c| match c {
        'o' => '0',
        'i' | 'l' => '1',
        c => c,
    };
    Typed::Recovery(code.chars().map(plain).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_as_people_type_them() {
        let app = |s: &str| Typed::App(s.into());
        let recovery = |s: &str| Typed::Recovery(s.into());
        for (typed, expected) in [
            ("123456", app("123456")),
            (" 123 456 ", app("123456")),
            ("1234567", recovery("1234567")),
            ("0123-4567-89ab-cdef", recovery("0123456789abcdef")),
            ("OL23 4567 89AB CDEF", recovery("0123456789abcdef")),
            ("", recovery("")),
        ] {
            assert_eq!(read_code(typed), expected, "{typed:?}");
        }
    }

    #[test]
    fn strengths() {
        use Method::{App, Passkey, Password, Recovery, Upstream};
        for (methods, expected) in [
            (&[Upstream][..], Strength::One),
            (&[Upstream, App], Strength::Two),
            (&[Password][..], Strength::One),
            (&[Password, App], Strength::Two),
            (&[Password, Recovery], Strength::Two),
            (&[App], Strength::Two),
            (&[Passkey], Strength::Passkey),
        ] {
            assert_eq!(Strength::of(methods), expected, "{methods:?}");
        }
        assert!(Strength::One < Strength::Two && Strength::Two < Strength::Passkey);
    }
}
