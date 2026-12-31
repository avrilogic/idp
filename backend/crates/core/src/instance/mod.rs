//! Two instances, one writes (specs/013-instances). PostgreSQL copies; this
//! module decides one thing only: which of the two may write. The decision is
//! a function of what is known, without clock, network or database.

pub mod witness;

#[cfg(test)]
mod course;
#[cfg(test)]
mod tests;

use crate::kernel::{Duration, Time};

pub use witness::{Ask, Line, Refused};

/// `1` or `2`.
pub type Number = u8;

/// The other one of the two.
pub const fn other(me: Number) -> Number {
    3 - me
}

/// So long the copy may be silent before the writer goes on alone.
pub const SILENT: Duration = Duration::seconds(5);
/// A writer that could not have a change confirmed for so long answers nobody.
pub const USELESS: Duration = Duration::seconds(10);
/// So long the copy misses a working writer before it asks the witness.
pub const GONE: Duration = Duration::seconds(20);

/// Who writes, as it stands in the database. The number rises with every
/// change of the writer and never goes down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// 0: there is one instance, and nothing of this module counts.
    pub term: i64,
    pub writer: Number,
    /// The writer goes on without its copy.
    pub alone: Option<Alone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alone {
    pub since: Time,
    /// Somebody said so; then nobody has to agree at a start.
    pub by_person: bool,
}

impl Standing {
    /// For an installation that has one instance.
    pub const ONE: Standing = Standing {
        term: 0,
        writer: 1,
        alone: None,
    };

    /// The next one: `writer` writes, with a number above this one and `seen`.
    /// The numbers of instance 1 are odd, those of 2 even. So two that know
    /// nothing of each other cannot take the same.
    pub fn next(&self, seen: i64, writer: Number) -> Standing {
        let above = self.term.max(seen) + 1;
        let odd = i64::from(writer % 2);
        Standing {
            term: above + (above + odd) % 2,
            writer,
            alone: None,
        }
    }

    /// Somebody says that `writer` takes over, and that the other one is off.
    /// The time is the number: a later word counts more than an earlier one of
    /// which this instance never heard, also one from before it was alone again
    /// or restored.
    pub fn by_word(&self, seen: i64, writer: Number, now: Time) -> Standing {
        Standing {
            alone: Some(Alone {
                since: now,
                by_person: true,
            }),
            ..self.next(seen.max(now.unix_timestamp()), writer)
        }
    }
}

/// The copy, as the writer's database sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copy {
    Missing,
    /// It follows, and still lacks something.
    Behind,
    /// It has everything, up to what is on its way.
    There,
}

/// My database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Base {
    /// It does not answer.
    Missing,
    /// There are no tables of idp in it.
    Empty,
    /// It takes changes.
    Writes {
        standing: Standing,
        /// A change counts only when the copy has it.
        waits: bool,
        copy: Copy,
    },
    /// It follows the other one and takes none.
    Copies {
        standing: Standing,
        streams: bool,
        /// The time of the last change that is here. A writer makes one every
        /// other second.
        last: Option<Time>,
    },
}

impl Base {
    pub fn standing(&self) -> Option<&Standing> {
        match self {
            Base::Writes { standing, .. } | Base::Copies { standing, .. } => Some(standing),
            Base::Missing | Base::Empty => None,
        }
    }
}

/// What the other one said about itself, not longer ago than a few seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// `None`: it does not reach its own database.
    pub standing: Option<Standing>,
    /// It takes changes and answers people.
    pub open: bool,
    /// Its database follows the other one.
    pub copies: bool,
    /// Its changes count, or have counted, without the other one.
    pub alone: bool,
}

/// What is known of the witness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Watch {
    /// There is none.
    None,
    Silent,
    Says(Line),
}

impl Watch {
    fn line(&self) -> Option<&Line> {
        match self {
            Watch::Says(line) => Some(line),
            Watch::None | Watch::Silent => None,
        }
    }
}

/// All that a decision needs.
#[derive(Clone, Debug)]
pub struct View {
    pub me: Number,
    pub base: Base,
    /// My addresses are open.
    pub open: bool,
    /// How long ago a change of mine was confirmed; since the start, if none
    /// was yet.
    pub unconfirmed: Duration,
    /// `None`: it does not answer.
    pub other: Option<Said>,
    /// How long I have missed a working writer: its answer, and its changes.
    pub gone: Duration,
    pub witness: Watch,
    /// The last change of the writer, "now the other one", has arrived while
    /// I was looking. So nothing can have happened since that I do not know.
    pub arrived: bool,
    /// My copy has changes of mine that I do not have.
    pub lost: bool,
    /// Whether that is known: what the other one says now, it had said before I
    /// looked at my own database.
    pub compared: bool,
}

/// Why nobody is answered here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The other one writes, and this one follows it.
    Copy,
    /// The same, but it does not follow at the moment.
    Behind,
    /// The other one writes, and this database went another way.
    Old,
    /// This database is an old one of the writer: the copy has more.
    Lost,
    /// Nobody has said yet that there are two.
    Unsaid,
    /// There is nothing in the database.
    Empty,
    /// The database does not answer.
    NoDatabase,
    /// Nobody agrees that this one may write.
    NobodyAnswers,
    /// No change can be saved.
    CannotSave,
}

/// What to do now. One step at a time: after it the view is another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// All is as it should be.
    Stay,
    /// Answer people.
    Open,
    /// Answer nobody.
    Close(Why),
    /// A change counts only when the copy has it, or at once.
    WaitForCopy(bool),
    /// Write down that the copy is missing, or that it is there again.
    NoteAlone,
    NoteTogether,
    /// The copy becomes the writer.
    Raise(Standing),
    /// It is raised already; its database does not say so yet.
    Record(Standing),
    /// Ask the witness, then look again.
    Ask(Ask),
}

/// Decides. Both instances run this once a second.
pub fn next(v: &View) -> Step {
    let step = decide(v);
    // Whoever has to do something first, does it closed or open as they are.
    match step {
        Step::Open if v.open => Step::Stay,
        other => other,
    }
}

fn decide(v: &View) -> Step {
    match &v.base {
        // It may come back. Until then nothing can be confirmed either.
        Base::Missing if v.open && v.unconfirmed < USELESS => Step::Stay,
        Base::Missing => Step::Close(Why::NoDatabase),
        Base::Empty => Step::Close(Why::Empty),
        Base::Copies {
            standing, streams, ..
        } => copy(v, standing, *streams),
        Base::Writes {
            standing,
            waits,
            copy,
        } => writer(v, standing, *waits, *copy),
    }
}

/// Whether the other one could have said no: that it has more than I do (T55).
/// It is silent and had time to answer, or cannot know.
fn asked(v: &View) -> bool {
    match &v.other {
        Some(said) if said.standing.is_some() => v.compared,
        _ => v.gone >= SILENT,
    }
}

/// Whether somebody else says that `s` still counts.
fn agreed(v: &View, s: &Standing) -> bool {
    let other = v.other.as_ref().is_some_and(|said| {
        !said.open
            && said.standing.as_ref().is_some_and(|theirs| {
                theirs.term < s.term || (theirs.term == s.term && theirs.writer == s.writer)
            })
    });
    let line = v.witness.line().filter(|_| asked(v));
    other || line.is_some_and(|l| l.term == s.term && l.writer == s.writer)
}

/// Whether somebody knows a higher number than `s`.
fn overtaken(v: &View, s: &Standing) -> bool {
    let theirs = v.other.as_ref().and_then(|said| said.standing.as_ref());
    theirs.is_some_and(|t| t.term > s.term) || v.witness.line().is_some_and(|l| l.term > s.term)
}

/// The witness has said that I am the writer, and my database does not know.
/// It could lie (T52), and mine could be an old one (T55). So the other one must
/// not contradict: by working, by having gone on without me, by a higher number
/// of its own, or by following me already with this one.
fn granted(v: &View, s: &Standing) -> Option<Standing> {
    let l = v.witness.line()?;
    let fits = match &v.other {
        None => v.gone >= GONE,
        Some(said) => {
            let known = |t: &Standing| {
                t.term <= s.term || (t.term <= l.term && t.writer == v.me && !said.copies)
            };
            !said.open && !said.alone && said.standing.as_ref().is_none_or(known)
        }
    };
    // Whoever takes over has no copy at first.
    (l.writer == v.me && l.term > s.term && l.alone && fits).then_some(Standing {
        term: l.term,
        writer: v.me,
        alone: None,
    })
}

fn copy(v: &View, s: &Standing, streams: bool) -> Step {
    if let Some(mine) = granted(v, s) {
        return Step::Raise(mine);
    }
    if s.writer == v.me && s.term > 0 {
        return if overtaken(v, s) {
            Step::Close(Why::Old)
        } else if v.arrived || agreed(v, s) {
            Step::Raise(s.clone())
        } else {
            Step::Close(Why::NobodyAnswers)
        };
    }
    // The witness knows whether the writer went on alone. If it did not, every
    // change that somebody was told of is here.
    let may = |l: &Line| l.term == s.term && l.writer == s.writer && !l.alone;
    if s.term > 0 && v.gone >= GONE && v.witness.line().is_some_and(may) {
        return Step::Ask(Ask::TakeOver { term: s.term });
    }
    Step::Close(if streams { Why::Copy } else { Why::Behind })
}

fn writer(v: &View, s: &Standing, waits: bool, copy: Copy) -> Step {
    if s.term == 0 {
        return Step::Close(Why::Unsaid);
    }
    if v.lost {
        return Step::Close(Why::Lost);
    }
    if let Some(mine) = granted(v, s) {
        return Step::Record(mine);
    }
    if s.writer != v.me || overtaken(v, s) {
        return Step::Close(Why::Old);
    }
    let by_person = s.alone.as_ref().is_some_and(|a| a.by_person);
    // Before that nothing may change, the line of the witness least of all: the
    // copy could not take over any more.
    if !v.open && !(asked(v) && (by_person || agreed(v, s))) {
        return Step::Close(Why::NobodyAnswers);
    }

    // Going alone: first the witness, then the database. The other way round
    // the copy could take over without having everything.
    if waits && copy == Copy::Missing && (v.unconfirmed >= SILENT || !v.open) {
        match &v.witness {
            Watch::None => return Step::WaitForCopy(false),
            Watch::Says(l) if l.term == s.term && l.alone => return Step::WaitForCopy(false),
            Watch::Says(_) => {
                return Step::Ask(Ask::Is {
                    term: s.term,
                    alone: true,
                });
            }
            Watch::Silent if by_person => return Step::WaitForCopy(false),
            // Without its word the copy may be taking over right now.
            Watch::Silent => {}
        }
    }
    if v.unconfirmed >= USELESS && v.open {
        return Step::Close(Why::CannotSave);
    }
    if !waits && s.alone.is_none() {
        return Step::NoteAlone;
    }
    // Together again: first the database, then a change of its own that has
    // arrived, then the witness.
    if !waits && copy == Copy::There {
        return Step::WaitForCopy(true);
    }
    if waits && copy == Copy::There && s.alone.is_some() {
        return Step::NoteTogether;
    }
    if let Watch::Says(l) = &v.witness {
        let alone = !waits || s.alone.is_some();
        let sure = alone || (copy == Copy::There && v.unconfirmed < SILENT);
        if sure && (l.term != s.term || l.writer != s.writer || l.alone != alone) {
            return Step::Ask(Ask::Is {
                term: s.term,
                alone,
            });
        }
    }
    if v.open || v.unconfirmed < SILENT {
        Step::Open
    } else {
        Step::Close(Why::CannotSave)
    }
}
