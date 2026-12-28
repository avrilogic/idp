//! Who has which role in a program, and the roles an administrator made.

use std::collections::BTreeSet;
use std::fmt;

use crate::kernel::{Duration, Kind, Result, Time, Uuid, refusal};

const MAX_WHY: usize = 200;
const MAX_NAME: usize = 80;
/// An end that lies further away is none.
const MAX_LENGTH: Duration = Duration::days(10 * 366);

/// A role of a program.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RoleName {
    /// One of the program, by its name in the manifest.
    Program(String),
    /// One that an administrator made.
    Own(Uuid),
}

/// As the program reads it.
impl fmt::Display for RoleName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoleName::Program(name) => f.write_str(name),
            RoleName::Own(id) => write!(f, "own:{id}"),
        }
    }
}

/// Whom a role is given to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Holder {
    Person(Uuid),
    Group(Uuid),
    /// Everybody who has an account.
    Everybody,
    /// Another program, for what it does by itself (specs/016-service-identity).
    Program(String),
}

/// As the log names it.
impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Holder::Person(id) => write!(f, "account:{id}"),
            Holder::Group(id) => write!(f, "group:{id}"),
            Holder::Everybody => f.write_str("everybody"),
            Holder::Program(id) => write!(f, "client:{id}"),
        }
    }
}

/// Somebody has a role. What is taken away stays, with its end.
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub id: Uuid,
    pub role: RoleName,
    pub to: Holder,
    /// Holds before this moment and not from it on.
    pub until: Option<Time>,
    pub why: String,
    /// None: on the command line.
    pub given_by: Option<Uuid>,
    pub given_at: Time,
    pub taken_by: Option<Uuid>,
    pub taken_at: Option<Time>,
    /// When a program last did something by it; for people nobody notes that.
    pub used_at: Option<Time>,
}

impl Grant {
    pub fn holds(&self, now: Time) -> bool {
        self.taken_at.is_none() && self.until.is_none_or(|end| now < end)
    }

    pub(super) fn take(&mut self, by: Option<Uuid>, now: Time) {
        (self.taken_by, self.taken_at) = (by, Some(now));
    }
}

/// Checks an end. Programs count in whole seconds.
pub(super) fn clean_until(until: Option<Time>, now: Time) -> Result<Option<Time>> {
    let Some(until) = until else {
        return Ok(None);
    };
    let until = until - Duration::nanoseconds(i64::from(until.nanosecond()));
    if until <= now || until > now + MAX_LENGTH {
        let text = "choose an end that lies ahead, or none";
        return Err(refusal(Kind::Invalid, text));
    }
    Ok(Some(until))
}

pub(super) fn clean_why(why: &str) -> Result<String> {
    line(why, 0, MAX_WHY, "the reason")
}

pub(super) fn line(text: &str, least: usize, most: usize, what: &str) -> Result<String> {
    let text = text.trim();
    let count = text.chars().count();
    if count < least || count > most || text.chars().any(char::is_control) {
        let text = format!("{what} must have {least} to {most} characters in one line");
        return Err(refusal(Kind::Invalid, text));
    }
    Ok(text.to_owned())
}

/// A role that an administrator made out of chosen actions. It never grows by
/// itself.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnRole {
    pub id: Uuid,
    pub name: String,
    pub actions: BTreeSet<String>,
    /// The version of the manifest when its actions were chosen.
    pub made_with: i64,
    pub gone_at: Option<Time>,
}

impl OwnRole {
    pub(super) fn clean_name(name: &str) -> Result<String> {
        line(name, 1, MAX_NAME, "the name")
    }
}
