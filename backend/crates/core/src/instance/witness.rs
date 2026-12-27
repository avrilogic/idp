//! The witness at a third place: one line that says who writes. It decides
//! nothing about the two, it only changes the line for whoever comes first
//! (specs/013-instances, FR-1320 to FR-1327).

use super::{Number, other};
use crate::kernel::{Duration, Time};

/// The witness lets the copy take over only if it has not heard from the
/// writer for so long. More than a writer needs to close.
pub const QUIET: Duration = Duration::seconds(15);
/// Changes by itself: one in this time, and so many in a day.
const APART: Duration = Duration::minutes(10);
const A_DAY: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub term: i64,
    pub writer: Number,
    /// The writer goes on without its copy, so the other one may not take over.
    pub alone: bool,
    /// When somebody took over by itself, during the last day.
    pub taken: Vec<Time>,
}

impl Line {
    /// Of a witness that knows nothing yet.
    pub const NEW: Line = Line {
        term: 0,
        writer: 1,
        alone: true,
        taken: vec![],
    };
}

/// What an instance wants of the witness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The copy: let me take over, if this number still counts.
    TakeOver { term: i64 },
    /// The writer: so it is.
    Is { term: i64, alone: bool },
}

/// Why the line stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The number does not count any more.
    TooLate,
    /// The writer went on without the copy.
    Alone,
    /// The writer was heard of a moment ago.
    Heard,
    /// The witness has not heard from the writer since its own start. Its line
    /// may be an old one.
    Unsure,
    /// It has happened too often. A person has to look.
    TooOften,
}

/// What the witness knows beside its line; none of it outlives a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    /// Since the writer was last heard of. `None`: not since the start.
    pub writer: Option<Duration>,
}

impl Line {
    /// Answers `from`. The change is written down before it is said.
    pub fn answer(&self, from: Number, ask: Ask, heard: Heard, now: Time) -> Result<Line, Refused> {
        let mut line = self.clone();
        match ask {
            Ask::Is { term, alone } => {
                // Higher numbers come from a hand-over or from a person.
                if term < self.term || (term == self.term && from != self.writer) {
                    return Err(Refused::TooLate);
                }
                (line.term, line.writer, line.alone) = (term, from, alone);
            }
            Ask::TakeOver { term } => {
                if term != self.term || from != other(self.writer) {
                    return Err(Refused::TooLate);
                }
                if self.alone {
                    return Err(Refused::Alone);
                }
                match heard.writer {
                    None => return Err(Refused::Unsure),
                    Some(ago) if ago < QUIET => return Err(Refused::Heard),
                    Some(_) => {}
                }
                line.taken.retain(|at| now - *at < Duration::DAY);
                let last = line.taken.last();
                if line.taken.len() >= A_DAY || last.is_some_and(|at| now - *at < APART) {
                    return Err(Refused::TooOften);
                }
                line.taken.push(now);
                // It has no copy until the other one follows it.
                (line.term, line.writer, line.alone) = (self.term + 1, from, true);
            }
        }
        Ok(line)
    }
}
