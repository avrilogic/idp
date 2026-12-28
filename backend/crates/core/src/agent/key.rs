//! A key: what a script or an agent works with in place of its owner, and never
//! with more than its owner has. One that an app got over OAuth is the same
//! thing, a connection; its secret changes by itself.

use std::collections::BTreeSet;

use super::{Place, invalid};
use crate::kernel::{Duration, Error, Kind, Result, TenantId, Time, Uuid, refusal};

const MAX_NAME: usize = 50;
const MAX_LIMITS: usize = 50;
/// An app that connects itself gets an end, at most so far away (FR-501).
pub const LONGEST: Duration = Duration::days(366);
/// The secret before goes on for so long, if its owner wants that.
const OVERLAP: Duration = Duration::DAY;

/// What a limit covers by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Read,
    /// And reading.
    Change,
}

/// What a key may do in one program at most.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limit {
    pub program: String,
    /// Also what a new version of the program brings of it.
    pub level: Option<Level>,
    /// Chosen one by one, beside that.
    pub actions: BTreeSet<String>,
    pub used_at: Option<Time>,
}

/// By its hash.
#[derive(Clone, Debug, PartialEq)]
pub struct Secret {
    pub hash: Vec<u8>,
    /// None: as long as the key.
    pub until: Option<Time>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyData {
    pub tenant: TenantId,
    pub id: Uuid,
    /// Counts the changes.
    pub version: i64,
    pub owner: Uuid,
    pub name: String,
    /// It decides by itself what it does. If not, it is a script.
    pub agent: bool,
    /// A connection, which is always an agent's: the address of the document in
    /// which the app says what it is.
    pub client: Option<String>,
    pub created_at: Time,
    /// None: until somebody ends it.
    pub until: Option<Time>,
    /// The newest first. A connection has none here.
    pub secrets: Vec<Secret>,
    pub limits: Vec<Limit>,
}

/// What its owner wants of a key.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub name: String,
    pub until: Option<Time>,
    pub limits: Vec<Limit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key(KeyData);

impl Limit {
    pub(super) fn covers(&self, action: &super::Action) -> bool {
        self.actions.contains(&action.name) || action.level.is_some_and(|l| Some(l) <= self.level)
    }

    /// For the log.
    fn words(&self) -> String {
        let level = self.level.map(|l| match l {
            Level::Read => "read",
            Level::Change => "change",
        });
        let all = level
            .into_iter()
            .chain(self.actions.iter().map(String::as_str));
        let all: Vec<&str> = all.collect();
        format!("{}: {}", self.program, all.join(" "))
    }
}

impl Key {
    /// Takes one back from the store, which keeps only what was checked.
    pub fn restore(data: KeyData) -> Key {
        Key(data)
    }

    pub fn data(&self) -> &KeyData {
        &self.0
    }

    pub(super) fn new(
        (tenant, id, owner): (TenantId, Uuid, Uuid),
        (agent, client): (bool, Option<String>),
        wanted: Wanted,
        places: &[Place],
        now: Time,
    ) -> Result<Key> {
        if client.is_some() && wanted.limits.len() > 1 {
            return Err(one_program());
        }
        check_until(client.is_some(), wanted.until, now)?;
        let agent = agent || client.is_some();
        Ok(Key(KeyData {
            tenant,
            id,
            version: 1,
            owner,
            name: clean_name(&wanted.name)?,
            agent,
            client,
            created_at: now,
            until: wanted.until,
            secrets: vec![],
            limits: check_limits(wanted.limits, &[], places)?,
        }))
    }

    pub(super) fn begin_with(&mut self, hash: Vec<u8>) {
        self.0.secrets = vec![Secret { hash, until: None }];
    }

    pub(super) fn check_version(&self, version: i64) -> Result<()> {
        if self.0.version != version {
            return Err(refusal(
                Kind::Conflict,
                "this key was changed meanwhile; load the page again",
            ));
        }
        Ok(())
    }

    /// Whether it can do more by this than before, or for longer.
    pub(super) fn change(&mut self, wanted: Wanted, places: &[Place], now: Time) -> Result<bool> {
        let k = &mut self.0;
        if k.until != wanted.until {
            check_until(k.client.is_some(), wanted.until, now)?;
        }
        let name = clean_name(&wanted.name)?;
        let limits = k.check_limits(wanted.limits, places)?;
        let wider = is_wider(&k.limits, &limits, places) || is_later(k.until, wanted.until);
        (k.name, k.limits, k.until) = (name, limits, wanted.until);
        k.version += 1;
        Ok(wider)
    }

    /// Lets it do one thing more.
    pub(super) fn allow(&mut self, program: &str, action: &str, places: &[Place]) -> Result<()> {
        let mut limits = self.0.limits.clone();
        match limits.iter_mut().find(|l| l.program == program) {
            Some(limit) => {
                limit.actions.insert(action.to_owned());
            }
            None => limits.push(Limit {
                program: program.to_owned(),
                actions: [action.to_owned()].into(),
                ..Limit::default()
            }),
        }
        self.0.limits = self.0.check_limits(limits, places)?;
        self.0.version += 1;
        Ok(())
    }

    /// Takes a new secret. `keep`: the one before works for another day, so that
    /// nothing stands still while it is replaced.
    pub(super) fn renew(&mut self, hash: Vec<u8>, keep: bool, now: Time) -> Result<()> {
        if self.0.client.is_some() {
            return Err(refusal(
                Kind::Precondition,
                "an app that is connected gets its secret by itself",
            ));
        }
        self.check_open(now)?;
        let before = self.0.secrets.first().cloned().filter(|_| keep);
        let before = before.map(|s| Secret {
            until: Some(now + OVERLAP),
            ..s
        });
        self.0.secrets = [Secret { hash, until: None }]
            .into_iter()
            .chain(before)
            .collect();
        self.0.version += 1;
        Ok(())
    }

    pub fn is_over(&self, now: Time) -> bool {
        self.0.until.is_some_and(|end| end <= now)
    }

    pub(super) fn check_open(&self, now: Time) -> Result<()> {
        if self.is_over(now) {
            return Err(refusal(
                Kind::Precondition,
                "this key has ended; give it a later end first",
            ));
        }
        Ok(())
    }

    pub(super) fn limit(&self, program: &str) -> Option<&Limit> {
        self.0.limits.iter().find(|l| l.program == program)
    }

    /// Whether it can ever do something there. A connection never gets another
    /// program: what one of them sees is worth nothing at the others (T59).
    pub(super) fn check_program(&self, program: &str) -> Result<()> {
        if self.0.client.is_some() && self.limit(program).is_none() {
            return Err(one_program());
        }
        Ok(())
    }

    /// For the log: who `agent:<id>` was is known there for good.
    pub(super) fn words(&self) -> String {
        let k = &self.0;
        let limits: Vec<String> = k.limits.iter().map(Limit::words).collect();
        let until = k
            .until
            .map_or("no end".to_owned(), |end| format!("until {}", end.date()));
        format!(
            "agent:{} {:?}; {}; {until}",
            k.id,
            k.name,
            limits.join("; ")
        )
    }
}

impl KeyData {
    fn check_limits(&self, new: Vec<Limit>, places: &[Place]) -> Result<Vec<Limit>> {
        let had = |l: &Limit| self.limits.iter().any(|h| h.program == l.program);
        if self.client.is_some() && !new.iter().all(had) {
            return Err(one_program());
        }
        check_limits(new, &self.limits, places)
    }
}

fn one_program() -> Error {
    refusal(
        Kind::Forbidden,
        "an app works in one program only, the one that it was connected with",
    )
}

/// Text from outside in one line, without what nobody sees and what turns the
/// words around it round (T56).
pub(super) fn plain(text: &str) -> String {
    let tricks = |c: &char| {
        matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let text: String = text.chars().filter(|c| !tricks(c)).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn clean_name(name: &str) -> Result<String> {
    let odd = name.trim().contains(char::is_control);
    let name = plain(name);
    if !(1..=MAX_NAME).contains(&name.chars().count()) || odd {
        return invalid(format!("the name must have 1 to {MAX_NAME} characters"));
    }
    Ok(name)
}

/// A key that its owner made goes on for as long as they say, also without an end:
/// one that stops by itself takes programs with it that nobody thinks of (FR-501).
fn check_until(app: bool, until: Option<Time>, now: Time) -> Result<()> {
    match until {
        None if app => invalid("an app needs an end"),
        Some(end) if end <= now => invalid("the end must be later than now"),
        Some(end) if app && end > now + LONGEST => invalid("an app ends after a year at most"),
        _ => Ok(()),
    }
}

/// What a key had may stay, also if its owner could not give it today: it does
/// nothing then (FR-502). Everything new has to be there, for keys, and the
/// owner's.
fn check_limits(new: Vec<Limit>, had: &[Limit], places: &[Place]) -> Result<Vec<Limit>> {
    if new.is_empty() {
        return invalid("choose at least one program");
    }
    if new.len() > MAX_LIMITS {
        return invalid(format!("at most {MAX_LIMITS} programs"));
    }
    let mut limits: Vec<Limit> = vec![];
    for limit in new {
        if limits.iter().any(|l| l.program == limit.program) {
            return invalid("a program is there twice");
        }
        if limit.level.is_none() && limit.actions.is_empty() {
            return invalid("choose what the key may do in each program");
        }
        let old = had.iter().find(|l| l.program == limit.program);
        let place = places.iter().find(|p| p.id == limit.program);
        if old.is_none() && place.is_none() {
            return invalid("a key does not work in this program");
        }
        let kept = |name: &String| old.is_some_and(|l| l.actions.contains(name));
        for name in limit.actions.iter().filter(|name| !kept(name)) {
            let action = place.and_then(|p| p.action(name));
            if !action.is_some_and(|a| a.for_keys && a.mine) {
                return invalid(format!("a key of yours cannot do {name:?} there"));
            }
        }
        limits.push(Limit {
            used_at: old.and_then(|l| l.used_at),
            ..limit
        });
    }
    limits.sort_by(|a, b| a.program.cmp(&b.program));
    Ok(limits)
}

fn is_wider(old: &[Limit], new: &[Limit], places: &[Place]) -> bool {
    new.iter().any(|n| {
        let Some(o) = old.iter().find(|o| o.program == n.program) else {
            return true;
        };
        let place = places.iter().find(|p| p.id == n.program);
        // One by one instead of a level is less, not more.
        let had = |name: &String| {
            let action = place.and_then(|p| p.action(name));
            o.actions.contains(name) || action.is_some_and(|a| o.covers(a))
        };
        n.level > o.level || !n.actions.iter().all(had)
    })
}

fn is_later(old: Option<Time>, new: Option<Time>) -> bool {
    old.is_some_and(|old| new.is_none_or(|new| new > old))
}
