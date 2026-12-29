//! The few words every module shares: errors with a kind, the actor of a
//! call, the clock and the source of ids.

use std::fmt;

pub use async_trait::async_trait;
pub use time::Duration;
pub use uuid::Uuid;

/// What went wrong in terms of the domain. The rpc edge turns it into a
/// Connect code (`rpcx.rs` in the server), nobody else does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The input breaks a rule on its own.
    Invalid,
    /// There is no such thing, or it belongs to somebody else.
    NotFound,
    /// Nobody is signed in.
    Unauthenticated,
    /// The actor may not do this.
    Forbidden,
    /// The actor may do it, but has to prove again that it is them.
    Unproven,
    /// A name that must be unique is taken.
    Exists,
    /// The state does not allow it.
    Precondition,
    /// Somebody changed it since the caller read it.
    Conflict,
    /// A limit is reached for now.
    Exhausted,
    /// Somebody else has to answer, and does not.
    Away,
}

/// A refusal carries a text for the caller. A fault is everything else: it is
/// logged and the caller learns nothing about it.
///
/// Like `anyhow::Error`, this type does not implement `std::error::Error`, so
/// that `?` turns any other error into a fault.
#[derive(Debug)]
pub enum Error {
    Refusal { kind: Kind, msg: String },
    Fault(Box<dyn std::error::Error + Send + Sync>),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// The kind of a refusal.
    pub fn kind(&self) -> Option<Kind> {
        match self {
            Error::Refusal { kind, .. } => Some(*kind),
            Error::Fault(_) => None,
        }
    }
}

/// Builds a refusal. The text says what is wrong and what to do.
pub fn refusal(kind: Kind, msg: impl Into<String>) -> Error {
    Error::Refusal {
        kind,
        msg: msg.into(),
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refusal { msg, .. } => f.write_str(msg),
            Error::Fault(e) => e.fmt(f),
        }
    }
}

impl<E: std::error::Error + Send + Sync + 'static> From<E> for Error {
    fn from(e: E) -> Self {
        Error::Fault(Box::new(e))
    }
}

/// One closed world: accounts, sessions, log. Every store method takes it, and
/// it is a type of its own so that no other id can stand in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TenantId(pub Uuid);

/// The signed-in person who makes a call. Every store method over owned data
/// takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor {
    pub tenant: TenantId,
    pub id: Uuid,
}

/// An administrator who may do what they are about to do. Only the module
/// `account` makes one, after it has checked the right for the call at hand;
/// handlers of what only administrators do ask for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admin {
    pub tenant: TenantId,
    pub id: Uuid,
    /// The network address the call comes from.
    pub address: String,
    /// The state of rights for which it was decided that they may do this
    /// without confirming it, or with. If it is another one when the change is
    /// written, the change does not happen.
    pub seen: Option<i64>,
}

impl Admin {
    pub fn origin(&self) -> Origin {
        Origin {
            seen: self.seen,
            ..Origin::person(self.id, &self.address)
        }
    }
}

/// Who did something, for the audit log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Person(Uuid),
    /// Somebody on the command line, so whoever owns the machine.
    Command,
    /// Somebody who is not signed in.
    Stranger,
    /// idp itself, when something is due.
    Clockwork,
}

/// Who does something and from which network address (empty on the command
/// line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub by: By,
    pub address: String,
    /// The state of rights that the change is about (see [`Admin::seen`]). The
    /// store refuses the entry in the log, and with it the change, if it is
    /// another one by then.
    pub seen: Option<i64>,
}

impl Origin {
    pub fn new(by: By, address: impl Into<String>) -> Origin {
        Origin {
            by,
            address: address.into(),
            seen: None,
        }
    }

    pub fn person(id: Uuid, address: impl Into<String>) -> Origin {
        Origin::new(By::Person(id), address)
    }

    pub fn command() -> Origin {
        Origin::new(By::Command, "")
    }

    pub fn clockwork() -> Origin {
        Origin::new(By::Clockwork, "")
    }

    /// An entry about `object`, e.g. `note(now, "account.suspend", "account", id)`.
    pub fn note(&self, at: Time, action: &'static str, kind: &str, id: impl fmt::Display) -> Note {
        Note {
            at,
            origin: self.clone(),
            action,
            object: format!("{kind}:{id}"),
            before: None,
            after: None,
        }
    }
}

/// One entry of the audit log. A store writes it in the transaction of the
/// change. People appear by id only: no name, no e-mail address, no secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub at: Time,
    pub origin: Origin,
    pub action: &'static str,
    /// What it was done to, as `kind:id`; empty if there is no such thing.
    pub object: String,
    /// The old and the new value of a setting.
    pub before: Option<String>,
    pub after: Option<String>,
}

/// How something is signed. It belongs to the key and to the program that
/// reads it, and is never read from what comes in (T5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Es256,
    /// For software that knows no better.
    Rs256,
}

/// A point in time, always in UTC.
pub type Time = time::OffsetDateTime;

/// Returns the current time. The core never reads a clock itself.
pub type Clock = fn() -> Time;

/// Returns a new id. The ids ascend with time (UUIDv7), so sorting by id
/// sorts by creation.
pub type Ids = fn() -> Uuid;
