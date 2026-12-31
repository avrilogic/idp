//! 100,000 random courses of the rules (FR-1328): two instances, a witness and
//! the lines between them. Everything breaks at random times, machines pause
//! and go on, messages get lost. The database is modelled by what PostgreSQL
//! promises: a change that waits counts when the copy has it.
//!
//! Looked for: a change that somebody was told of is never lost, two never
//! have a change confirmed at the same time, and when all is well again, one
//! writes. And the same with a witness that lies as long as it likes, while the
//! two reach each other (FR-1322).

use super::*;
use crate::instance::witness::Heard;

/// xorshift64*: the same course for the same number.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % sides
    }
}

#[derive(Clone, Default)]
struct Database {
    /// Every change in it, in order. `(who, number)`.
    log: Vec<(Number, u32)>,
    standing: Option<Standing>,
    writes: bool,
    waits: bool,
    /// Follows the other one, and went no way of its own.
    follows: bool,
}

struct Machine {
    me: Number,
    db: Database,
    on: bool,
    /// The program stands still; the world goes on.
    paused: bool,
    disk: bool,
    open: bool,
    confirmed: i64,
    /// Last time a working writer was seen.
    seen: i64,
    arrived: bool,
    writer_before: Number,
    /// Seconds of its own clock for ten of the world.
    speed: i64,
    /// Somebody said "it is off" and took over, so it stays off until that is
    /// known to the witness, or until it is copied anew.
    kept_off: bool,
}

struct World {
    now: i64,
    m: [Machine; 2],
    line: Line,
    /// There is one in the settings.
    witness: bool,
    witness_on: bool,
    heard: Option<i64>,
    /// Between the two, and from each to the witness.
    between: bool,
    to_witness: [bool; 2],
    told: Vec<(Number, u32)>,
    count: u32,
    liar: bool,
}

fn at(s: i64) -> Time {
    Time::UNIX_EPOCH + Duration::days(9) + Duration::seconds(s)
}

impl World {
    fn new(with_witness: bool) -> World {
        let first = Standing {
            term: 1,
            writer: 1,
            alone: None,
        };
        let machine = |me| Machine {
            me,
            db: Database {
                log: vec![],
                standing: Some(first.clone()),
                writes: me == 1,
                waits: me == 1,
                follows: me == 2,
            },
            on: true,
            paused: false,
            disk: true,
            open: false,
            confirmed: 0,
            seen: 0,
            arrived: false,
            writer_before: 1,
            speed: 10,
            kept_off: false,
        };
        World {
            now: 0,
            m: [machine(1), machine(2)],
            line: Line {
                term: 1,
                writer: 1,
                alone: false,
                taken: vec![],
            },
            witness: with_witness,
            witness_on: with_witness,
            heard: None,
            between: true,
            to_witness: [true, true],
            told: vec![],
            count: 0,
            liar: false,
        }
    }

    /// The copying between the databases works from `w` to the other.
    fn copies(&self, w: usize) -> bool {
        let c = 1 - w;
        self.between
            && self.m[w].on
            && self.m[c].on
            && self.m[c].disk
            && self.m[w].db.writes
            && self.m[c].db.follows
    }

    /// Writes a change; says whether it is confirmed.
    fn change(&mut self, w: usize, what: impl FnOnce(&mut Database)) -> bool {
        if !(self.m[w].on && self.m[w].disk && self.m[w].db.writes) {
            return false;
        }
        what(&mut self.m[w].db);
        if self.copies(w) {
            let (log, standing) = (self.m[w].db.log.clone(), self.m[w].db.standing.clone());
            let c = &mut self.m[1 - w];
            (c.db.log, c.db.standing) = (log, standing);
            c.seen = self.now;
            return true;
        }
        !self.m[w].db.waits
    }

    fn view(&self, i: usize) -> View {
        let (m, o) = (&self.m[i], &self.m[1 - i]);
        let own = |since: i64| Duration::seconds((self.now - since) * m.speed / 10);
        let standing = m.db.standing.clone().unwrap();
        View {
            me: m.me,
            base: if m.db.writes {
                Base::Writes {
                    standing,
                    waits: m.db.waits,
                    copy: if self.copies(i) {
                        Copy::There
                    } else {
                        Copy::Missing
                    },
                }
            } else {
                Base::Copies {
                    standing,
                    streams: self.copies(1 - i),
                    last: None,
                }
            },
            open: m.open,
            unconfirmed: own(m.confirmed),
            other: (self.between && o.on && !o.paused).then(|| Said {
                standing: o.db.standing.clone(),
                open: o.open,
                copies: !o.db.writes,
                alone: o.db.standing.as_ref().unwrap().alone.is_some()
                    || (o.db.writes && !o.db.waits),
            }),
            gone: own(m.seen),
            witness: match (self.witness_on, self.to_witness[i]) {
                _ if !self.witness => Watch::None,
                (true, true) => Watch::Says(self.line.clone()),
                _ => Watch::Silent,
            },
            arrived: m.arrived,
            // A snapshot comes back only in the tables of `tests.rs`.
            lost: false,
            compared: true,
        }
    }

    fn step(&mut self, i: usize, dice: &mut Dice) {
        if !self.m[i].on || self.m[i].paused {
            return;
        }
        // Every other second a change that means nothing.
        if self.m[i].db.writes && self.change(i, |_| {}) {
            self.m[i].confirmed = self.now;
        }
        let working = self.m[i].open && self.now - self.m[i].confirmed < 10;
        if working && self.witness_on && self.to_witness[i] && self.line.writer == self.m[i].me {
            self.heard = Some(self.now);
        }
        let o = 1 - i;
        let seen = self.between && self.m[o].on && !self.m[o].paused && self.m[o].open;
        if seen && self.now - self.m[o].confirmed < 10 {
            self.m[i].seen = self.now;
        }
        let writer = self.m[i].db.standing.as_ref().unwrap().writer;
        if !self.m[i].db.writes && writer == self.m[i].me && self.m[i].writer_before != writer {
            self.m[i].arrived = true;
        }
        self.m[i].writer_before = writer;

        let v = self.view(i);
        match next(&v) {
            Step::Stay => {}
            Step::Open => self.m[i].open = true,
            Step::Close(_) => self.m[i].open = false,
            Step::WaitForCopy(yes) => {
                if self.m[i].disk {
                    self.m[i].db.waits = yes;
                }
            }
            Step::NoteAlone => {
                let since = at(self.now);
                self.change(i, |db| {
                    db.standing.as_mut().unwrap().alone = Some(Alone {
                        since,
                        by_person: false,
                    });
                });
            }
            Step::NoteTogether => {
                // The program waits for the answer; without one it is as before.
                let before = self.m[i].db.standing.clone();
                if !self.change(i, |db| db.standing.as_mut().unwrap().alone = None) {
                    self.m[i].db.standing = before;
                }
            }
            Step::Raise(s) => {
                let db = &mut self.m[i].db;
                (db.writes, db.waits, db.follows) = (true, false, false);
                if dice.roll(10) > 0 {
                    db.standing = Some(s);
                } // Else it dies in between; the next look has to find it.
            }
            Step::Record(s) => self.m[i].db.standing = Some(s),
            Step::Ask(ask) => {
                if !(self.witness_on && self.to_witness[i]) {
                    return;
                }
                let heard = Heard {
                    writer: self.heard.map(|h| Duration::seconds(self.now - h)),
                };
                if let Ok(line) = self.line.answer(self.m[i].me, ask, heard, at(self.now)) {
                    self.line = line;
                }
            }
        }
    }

    /// Somebody changes something at whoever answers.
    fn people(&mut self) -> Vec<Number> {
        let mut confirmed = vec![];
        for i in 0..2 {
            if self.m[i].open && !self.m[i].paused {
                self.count += 1;
                let new = (self.m[i].me, self.count);
                if self.change(i, |db| db.log.push(new)) {
                    self.told.push(new);
                    confirmed.push(self.m[i].me);
                }
            }
        }
        confirmed
    }

    /// Whatever the witness says; and what happens while the two reach each other.
    fn lie(&mut self, dice: &mut Dice) {
        let i = usize::try_from(dice.roll(2)).unwrap();
        match dice.roll(8) {
            0..5 => {
                let theirs = self.m[i].db.standing.as_ref().unwrap().term;
                self.line = Line {
                    term: theirs - 1 + i64::try_from(dice.roll(4)).unwrap(),
                    writer: if dice.roll(2) == 0 { 1 } else { 2 },
                    alone: dice.roll(3) > 0,
                    taken: vec![],
                };
                self.heard = Some(self.now - 60);
            }
            5 => self.to_witness[i] = !self.to_witness[i],
            6 => self.m[i].disk = !self.m[i].disk,
            _ => self.follow(i),
        }
    }

    fn accident(&mut self, dice: &mut Dice) {
        if self.liar {
            return self.lie(dice);
        }
        let i = usize::try_from(dice.roll(2)).unwrap();
        match dice.roll(12) {
            0 => self.between = !self.between,
            1 | 2 => self.to_witness[i] = !self.to_witness[i],
            3 => self.witness_on = self.witness && !self.witness_on,
            4 => {
                // It has to ask again when it comes back.
                self.m[i].on = !self.m[i].on && self.may_come_back(i);
                (self.m[i].open, self.m[i].paused) = (false, false);
                (self.m[i].confirmed, self.m[i].seen) = (self.now, self.now);
                self.m[i].arrived = false;
                self.m[i].writer_before = self.m[i].me;
            }
            5 => self.m[i].paused = !self.m[i].paused,
            6 => self.m[i].disk = !self.m[i].disk,
            7 => self.heard = None, // The witness was started again.
            8 => self.by_person(i),
            9 | 10 => self.hand_over(i),
            _ => self.follow(i),
        }
    }

    fn may_come_back(&mut self, i: usize) -> bool {
        if self.m[i].kept_off {
            let theirs = self.m[1 - i].db.standing.as_ref().unwrap().term;
            let mine = self.m[i].db.standing.as_ref().unwrap();
            let word = mine.alone.as_ref().is_some_and(|a| a.by_person);
            if word || !self.witness || self.line.term < theirs {
                self.copy_anew(i);
            } else {
                self.m[i].kept_off = false;
            }
        }
        !self.m[i].kept_off
    }

    /// `follow.sh`, which refuses while this one writes or the other does not.
    fn follow(&mut self, i: usize) {
        if self.m[i].on && !self.m[i].open && self.m[i].db.writes {
            self.copy_anew(i);
        }
    }

    fn copy_anew(&mut self, i: usize) {
        let o = 1 - i;
        if self.between && self.m[o].on && self.m[o].open && self.m[o].db.writes {
            let from = self.m[o].db.clone();
            self.m[i].db = Database {
                writes: false,
                waits: false,
                follows: true,
                ..from
            };
            self.m[i].writer_before = self.m[o].me;
            (self.m[i].arrived, self.m[i].kept_off) = (false, false);
        }
    }

    /// `hand-over`: closed first, then the last change. If it does not arrive,
    /// it is there all the same, and nobody knows whether it did.
    fn hand_over(&mut self, i: usize) {
        if self.m[i].open && !self.m[i].paused && self.copies(i) {
            self.m[i].open = false;
            let to = self.m[1 - i].me;
            let next = self.m[i].db.standing.as_ref().unwrap().next(0, to);
            if self.count.is_multiple_of(3) {
                self.between = false;
            }
            self.change(i, |db| db.standing = Some(next));
        }
    }

    /// `take-over --the-other-is-off`, and it is. What the other one knew alone
    /// is lost, and somebody has said yes to that.
    fn by_person(&mut self, i: usize) {
        let o = 1 - i;
        if self.m[o].on || !self.m[i].on || self.m[i].open {
            return;
        }
        let seen = if self.witness_on && self.to_witness[i] {
            self.line.term
        } else {
            0
        };
        let db = &mut self.m[i].db;
        let me = if i == 0 { 1 } else { 2 };
        let word = db
            .standing
            .as_ref()
            .unwrap()
            .by_word(seen, me, at(self.now));
        (db.writes, db.waits, db.follows) = (true, false, false);
        db.standing = Some(word);
        self.m[o].kept_off = true;
        let there = self.m[i].db.log.clone();
        self.told.retain(|one| there.contains(one));
    }

    fn all_is_well(&mut self) {
        (self.between, self.witness_on) = (true, self.witness);
        self.to_witness = [true, true];
        for m in &mut self.m {
            (m.on, m.paused, m.disk) = (m.on || !m.kept_off, false, true);
        }
    }
}

/// Returns how often somebody took over by itself.
fn run(number: u64, liar: bool) -> usize {
    let mut dice = Dice(number.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut w = World::new(liar || !number.is_multiple_of(4));
    w.liar = liar;
    for m in &mut w.m {
        m.speed = 8 + i64::try_from(dice.roll(5)).unwrap();
    }
    for _ in 0..20 {
        w.now += 1;
        w.step(0, &mut dice);
        w.step(1, &mut dice);
    }
    assert!(w.m[0].open && !w.m[1].open, "course {number}: the start");
    let mut last = 1;
    for _ in 0..150 {
        w.now += 1;
        if dice.roll(12) == 0 {
            w.accident(&mut dice);
        }
        let first = usize::try_from(dice.roll(2)).unwrap();
        w.step(first, &mut dice);
        w.step(1 - first, &mut dice);
        let open = w.m.iter().filter(|m| m.open && !m.paused).count();
        assert!(open < 2, "course {number}, second {}: two answer", w.now);
        let confirmed = w.people();
        assert!(
            confirmed.len() < 2,
            "course {number}, second {}: two write",
            w.now
        );
        for who in confirmed {
            let m = &w.m[usize::from(who) - 1];
            if who != last {
                // Whoever takes over by itself knows all that somebody was told.
                for one in &w.told {
                    assert!(
                        m.db.log.contains(one),
                        "course {number}, second {}: {one:?} is lost",
                        w.now
                    );
                }
            }
            last = who;
        }
    }
    if liar {
        // Nobody may write in the end: that is all it can do.
        return usize::from(w.m[1].db.writes);
    }
    w.all_is_well();
    for _ in 0..60 {
        w.now += 1;
        w.step(0, &mut dice);
        w.step(1, &mut dice);
        for i in 0..2 {
            w.follow(i);
            w.m[i].on = w.m[i].on || w.may_come_back(i);
        }
    }
    let open: Vec<Number> = w.m.iter().filter(|m| m.open).map(|m| m.me).collect();
    assert_eq!(open.len(), 1, "course {number}: afterwards {open:?} write");
    w.line.taken.len()
}

fn courses(of_each: u64, liar: bool) -> usize {
    let some = move |t: u64| -> usize {
        let numbers = (1..=of_each).map(|n| t * of_each + n);
        numbers.map(|n| run(n, liar)).sum()
    };
    let threads: Vec<_> = (0..8)
        .map(|t| std::thread::spawn(move || some(t)))
        .collect();
    let all = threads.into_iter();
    all.map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
        .sum()
}

#[test]
fn a_hundred_thousand_courses() {
    let taken = courses(12_500, false);
    assert!(taken > 5_000, "only {taken} times somebody took over");
}

#[test]
fn a_witness_that_lies_loses_nothing() {
    let changed = courses(2_500, true);
    assert!(changed > 1_000, "only {changed} times it changed anything");
}
