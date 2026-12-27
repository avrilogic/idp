//! A program asks to be connected without a pairing key (specs/012-pairing,
//! US5). It gets a code and shows it; an administrator who types that code has
//! the right program before them, whatever it calls itself (T47).

use super::pairing::{Registration, host_of};
use super::{Problem, problem};
use crate::kernel::{Duration, Kind, Result, TenantId, Time, Uuid, refusal};

/// As long as one waits, and as long as a no is remembered.
const LENGTH: Duration = Duration::DAY;
/// So many wait at once, those that were refused included.
const MOST: usize = 20;
/// So many of them from one network address.
const MOST_FROM_ONE: usize = 3;
const CODE_LENGTH: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct AskingData {
    pub tenant: TenantId,
    pub id: Uuid,
    /// The public key that it signs with.
    pub key: String,
    /// Eight letters; [`Asking::code`] writes them for people.
    pub code: String,
    /// Where all its addresses are.
    pub host: String,
    pub told: Registration,
    /// The network address it comes from.
    pub from: String,
    pub asked_at: Time,
    pub ends_at: Time,
    /// An administrator said no.
    pub refused_at: Option<Time>,
}

/// A program that waits for an administrator. It changes through its methods
/// only, and is gone once it is connected.
#[derive(Clone, Debug, PartialEq)]
pub struct Asking(AskingData);

impl Asking {
    pub(super) fn new(
        (tenant, id, key): (TenantId, Uuid, &str),
        code: String,
        (told, host): (Registration, String),
        from: &str,
        now: Time,
    ) -> Asking {
        Asking(AskingData {
            tenant,
            id,
            key: key.to_owned(),
            code,
            host,
            told: told.plain(),
            from: from.to_owned(),
            asked_at: now,
            ends_at: now + LENGTH,
            refused_at: None,
        })
    }

    /// For stores.
    pub fn restore(data: AskingData) -> Asking {
        Asking(data)
    }

    pub fn data(&self) -> &AskingData {
        &self.0
    }

    /// The code as people read and type it.
    pub fn code(&self) -> String {
        let (one, two) = self.0.code.split_at(CODE_LENGTH / 2);
        format!("{one}-{two}")
    }

    /// What it calls itself. Nobody has checked it.
    pub fn name(&self) -> &str {
        let told = &self.0.told;
        let names = [&told.name, &told.software.id, &self.0.host];
        let name = names.into_iter().find(|n| !n.trim().is_empty());
        name.map_or("", |n| n.trim())
    }

    pub fn is_waiting(&self, now: Time) -> bool {
        self.0.refused_at.is_none() && now < self.0.ends_at
    }

    /// Whether it says the same as before.
    pub(super) fn says(&self, told: &Registration) -> bool {
        self.0.told == told.clone().plain()
    }

    /// It says something else than before. The code of before does not count any
    /// more: whoever has looked at it has seen something else. Its time goes on.
    pub(super) fn say(&mut self, code: String, told: Registration, host: String) {
        (self.0.code, self.0.told, self.0.host) = (code, told.plain(), host);
    }

    pub(super) fn refuse(&mut self, now: Time) -> Result<()> {
        if !self.is_waiting(now) {
            return Err(nobody_waits());
        }
        self.0.refused_at = Some(now);
        Ok(())
    }

    /// Whether one more from this network address may wait beside these.
    pub(super) fn room(all: &[Asking], from: &str) -> std::result::Result<(), Problem> {
        let here = all.iter().filter(|a| a.0.from == from).count();
        match all.len() < MOST && here < MOST_FROM_ONE {
            true => Ok(()),
            false => Err(too_many()),
        }
    }
}

pub(super) fn too_many() -> Problem {
    problem(
        "temporarily_unavailable",
        "too many programs wait to be connected; an administrator of idp can refuse them",
    )
}

pub(super) fn nobody_waits() -> crate::kernel::Error {
    let text = "no program waits with this code; look at the code that the program shows now";
    refusal(Kind::NotFound, text)
}

/// The code out of what somebody typed: with or without the line in it, and in
/// small letters, too.
pub(super) fn code_of(typed: &str) -> Option<String> {
    let mut code = typed.to_uppercase();
    code.retain(|c| !c.is_whitespace() && c != '-');
    (code.len() == CODE_LENGTH && code.bytes().all(|b| b.is_ascii_uppercase())).then_some(code)
}

impl Registration {
    /// What a program says about itself, without how it says it.
    fn plain(self) -> Registration {
        Registration {
            client: None,
            method: None,
            keys: vec![],
            ..self
        }
    }
}

/// Whether one of these addresses is at a host.
pub(super) fn is_at(redirects: &[String], host: &str) -> bool {
    redirects
        .iter()
        .any(|a| host_of(a).as_deref() == Some(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64) -> Time {
        Time::UNIX_EPOCH + Duration::hours(hours)
    }

    fn asking(from: &str) -> Asking {
        let told = Registration {
            redirects: vec!["https://notes.example.test/back".into()],
            keys: vec!["{}".into()],
            ..Registration::default()
        };
        let who = (TenantId(Uuid::nil()), Uuid::nil(), "key");
        let host = "notes.example.test".into();
        Asking::new(who, "WDJBMJHT".into(), (told, host), from, at(0))
    }

    #[test]
    fn it_waits_for_a_day_or_until_somebody_says_no() {
        let mut a = asking("10.0.0.1");
        assert!(a.is_waiting(at(23)) && !a.is_waiting(at(24)));
        assert!(a.clone().refuse(at(24)).is_err(), "over anyway");
        a.refuse(at(1)).unwrap();
        assert!(!a.is_waiting(at(2)) && a.refuse(at(2)).is_err());
    }

    /// T47: what an administrator has read is what they connect.
    #[test]
    fn another_word_is_another_code() {
        let mut a = asking("10.0.0.1");
        let same = Registration {
            keys: vec!["{ }".into()],
            method: Some("private_key_jwt".into()),
            ..a.data().told.clone()
        };
        assert!(a.says(&same));
        let other = Registration {
            name: "Payroll".into(),
            ..same
        };
        assert!(!a.says(&other));
        a.say(
            "BCDFGHJK".into(),
            other.clone(),
            "notes.example.test".into(),
        );
        assert!(a.says(&other));
        assert_eq!((a.code().as_str(), a.name()), ("BCDF-GHJK", "Payroll"));
        assert_eq!(a.data().ends_at, at(24), "that wins no time");
    }

    #[test]
    fn its_name() {
        let mut a = asking("10.0.0.1");
        assert_eq!(a.name(), "notes.example.test");
        a.0.told.software.id = "field_notes".into();
        assert_eq!(a.name(), "field_notes");
        a.0.told.name = " Field Notes ".into();
        assert_eq!(a.name(), "Field Notes");
    }

    /// T28: nobody fills the list.
    #[test]
    fn how_many_wait() {
        let all = |n: usize| (0..n).map(|i| asking(&format!("10.0.0.{}", i / 3)));
        for (n, from, fits) in [
            (0, "10.0.0.0", true),
            (2, "10.0.0.0", true),
            (3, "10.0.0.0", false),
            (19, "10.0.0.7", true),
            (20, "10.0.0.7", false),
        ] {
            let all: Vec<Asking> = all(n).collect();
            assert_eq!(Asking::room(&all, from).is_ok(), fits, "{n} {from}");
        }
    }

    #[test]
    fn typed_codes() {
        for typed in ["WDJB-MJHT", " wdjb mjht ", "wdjbmjht", "W-D-J-B-MJHT"] {
            assert_eq!(code_of(typed).as_deref(), Some("WDJBMJHT"), "{typed}");
        }
        for typed in ["", "WDJB", "WDJB-MJHT-X", "WDJB-MJH1", "WDJB-MJHß"] {
            assert_eq!(code_of(typed), None, "{typed}");
        }
    }
}
