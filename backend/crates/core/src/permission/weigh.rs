//! Who gains and who loses by a change: by trying all cases, never by reading
//! what the change says about itself (T40).

use std::collections::{BTreeMap, BTreeSet};

use idp_rights::{
    Answer, By, Condition, Factor, Grant, Key, Level, Needed, Network, Now, Rights, Rule, Step,
    Who, Whom,
};

use super::state::{Program, State, Subject};
use crate::kernel::{Time, Uuid};

/// What a change does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    /// The programs where something is different.
    pub programs: Vec<InProgram>,
}

/// Somebody and an action.
pub type Can = (Subject, String);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InProgram {
    pub program: String,
    /// The people who may use it from now on, or no more.
    pub let_in: Vec<Uuid>,
    pub shut_out: Vec<Uuid>,
    /// Who can do what that they could not do before, wherever they were.
    pub gains: Vec<Can>,
    pub loses: Vec<Can>,
    /// They can do it before and after, and the end moves.
    pub longer: Vec<Can>,
    pub shorter: Vec<Can>,
    /// They can do it before and after, but in more or in fewer cases: from
    /// elsewhere, signed in otherwise, or by a key.
    pub freer: Vec<Can>,
    pub stricter: Vec<Can>,
    pub weaker: Vec<Weaker>,
    /// Somebody gets more that manages.
    pub manages: bool,
    /// People could manage something here, and nobody can any more. A program
    /// that still can does not help them.
    pub nobody_manages: bool,
}

/// An action protects itself less than before, and these can do it.
#[derive(Clone, Debug, PartialEq)]
pub struct Weaker {
    pub action: String,
    pub what: Safeguard,
    pub who: Vec<Subject>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Safeguard {
    /// It managed, and does not count as that any more: rules miss it.
    Level,
    /// Keys and agents may do it now.
    PersonOnly,
}

/// What somebody can do at this moment and could not after a change, where they
/// are and as they signed in. They could elsewhere, or otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct FromHere {
    pub program: String,
    /// None: signing in again does not help.
    pub needs: Option<Needed>,
    pub actions: Vec<String>,
}

impl InProgram {
    fn all_gains(&self) -> impl Iterator<Item = &Can> {
        self.gains.iter().chain(&self.longer).chain(&self.freer)
    }

    fn all_losses(&self) -> impl Iterator<Item = &Can> {
        self.loses.iter().chain(&self.shorter).chain(&self.stricter)
    }
}

impl Effect {
    /// Whether somebody gets more that manages: that needs a touch.
    pub fn manages(&self) -> bool {
        self.programs.iter().any(|p| p.manages)
    }

    /// Whether anybody gets more, by a role or by a weaker safeguard.
    pub fn gives(&self) -> bool {
        let gives = |p: &InProgram| p.all_gains().next().is_some() || !p.weaker.is_empty();
        self.programs.iter().any(gives)
    }

    /// For the log: how much, not who, for that can be many.
    pub fn in_words(&self) -> String {
        let all = self.programs.iter().map(|p| {
            let mut words = vec![];
            let who = |all: Vec<&Can>| {
                let who: BTreeSet<_> = all.iter().map(|(who, _)| who).collect();
                let actions: BTreeSet<_> = all.iter().map(|(_, a)| a.as_str()).collect();
                let actions: Vec<_> = actions.into_iter().collect();
                let (people, programs): (Vec<_>, Vec<_>) = who
                    .into_iter()
                    .partition(|who| matches!(who, Subject::Person(_)));
                let count = |n: usize, one: &str, many: &str| match n {
                    0 => None,
                    1 => Some(format!("1 {one}")),
                    n => Some(format!("{n} {many}")),
                };
                let all = [
                    count(people.len(), "person", "people"),
                    count(programs.len(), "program", "programs"),
                ];
                let all: Vec<_> = all.into_iter().flatten().collect();
                format!("{}: {}", all.join(" and "), actions.join(" "))
            };
            if !p.let_in.is_empty() {
                words.push(format!("lets in {}", p.let_in.len()));
            }
            if !p.shut_out.is_empty() {
                words.push(format!("shuts out {}", p.shut_out.len()));
            }
            let gains: Vec<_> = p.all_gains().collect();
            if !gains.is_empty() {
                words.push(format!("gives {}", who(gains)));
            }
            let loses: Vec<_> = p.all_losses().collect();
            if !loses.is_empty() {
                words.push(format!("takes from {}", who(loses)));
            }
            for w in &p.weaker {
                words.push(format!("{} is less protected", w.action));
            }
            if p.nobody_manages {
                words.push("nobody manages it any more".to_owned());
            }
            format!("{}: {}", p.program, words.join(", "))
        });
        let all: Vec<String> = all.collect();
        if all.is_empty() {
            "nothing changes for anybody".to_owned()
        } else {
            all.join("; ")
        }
    }
}

/// All that counts in a program: what people have there, and what other programs.
#[derive(Debug, Default, PartialEq)]
pub(super) struct All {
    pub rights: Rights,
    pub programs: BTreeMap<String, Vec<Grant>>,
}

/// Whoever asks, by the name that they have in the rights.
#[derive(Clone, Copy, Debug)]
pub(super) enum Asks<'a> {
    Person(&'a str),
    /// One that may do whatever its owner may.
    Key(&'a str),
    Program(&'a str),
}

impl All {
    pub fn of(state: &State, p: &Program, now: Time) -> All {
        All {
            rights: state.rights(p, now),
            programs: state.programs_in(p, now),
        }
    }

    fn given(&self, program: &str) -> Option<&[Grant]> {
        self.programs.get(program).map(Vec::as_slice)
    }

    /// The code of the kit, for each of them.
    pub fn explain<'a>(
        &'a self,
        who: Asks<'_>,
        action: &'a str,
        now: &Now,
        tell: &mut dyn FnMut(Step<'a>),
    ) -> Answer {
        let who = match who {
            Asks::Person(sub) => Who::person(sub),
            Asks::Key(owner) => Who::key(owner, Key::All),
            Asks::Program(id) => {
                let program = self.rights.for_program(self.given(id));
                return program.explain(action, &[], now, tell);
            }
        };
        self.rights.explain(&who, action, &[], now, tell)
    }

    /// Until when somebody has an action, whatever rules say: not at all, until
    /// then, without end.
    fn end(&self, who: Asks<'_>, action: &str, time: i64) -> Option<i64> {
        let (given, grants) = match who {
            Asks::Person(sub) | Asks::Key(sub) => (
                self.rights.people.get(sub).map(Vec::as_slice),
                self.rights.grants(sub, action, time),
            ),
            Asks::Program(id) => {
                let given = self.given(id);
                (given, self.rights.for_program(given).grants(action, time))
            }
        };
        let ends = grants.map(|(by, _)| match by {
            By::Everyone(_) => i64::MAX,
            By::Grant(id) => {
                let grant = given.into_iter().flatten().find(|g| g.id == id);
                grant.and_then(|g| g.until).unwrap_or(i64::MAX)
            }
        });
        ends.max()
    }

    /// Whether somebody can do something at all, in one case or another.
    pub fn ever(&self, who: Asks<'_>, action: &str, time: i64) -> bool {
        let cases = cases(&[&self.rights], time);
        Reach::new(self, &cases).of(who, action).0.is_some()
    }

    /// The rules that stand between somebody and what a role of theirs contains:
    /// a person as they are in person, a program as it is.
    pub fn limits<'a>(&'a self, who: Asks<'_>, action: &'a str, time: i64) -> Vec<&'a Rule> {
        let now = Now {
            time,
            ..Now::default()
        };
        let mut found = vec![];
        self.explain(who, action, &now, &mut |step| {
            if let Step::Rule(rule, _) = step {
                found.push(rule);
            }
        });
        found
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    InPerson,
    ByKey,
    /// A program, for itself. It signs in nowhere.
    ForItself,
}

/// One way to stand before a program: somewhere, and signed in somehow if it is
/// somebody in person.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Case {
    way: Way,
    now: Now,
}

/// All cases that a rule or an action could tell apart. More there are not: a
/// condition asks for a network, for what somebody signed in with, or for when.
fn cases(all: &[&Rights], time: i64) -> Vec<Case> {
    let now = Now {
        time,
        ..Now::default()
    };
    let rules: Vec<&Rule> = all.iter().flat_map(|r| &r.rules).collect();
    let mut actions = all.iter().flat_map(|r| r.actions.values());
    if rules.is_empty() && actions.all(|a| a.proof.is_none()) {
        return [Way::InPerson, Way::ForItself]
            .map(|way| Case { way, now })
            .into();
    }
    let networks = rules
        .iter()
        .flat_map(|r| &r.unless)
        .filter_map(|c| match c {
            Condition::Network(ranges) => Some(ranges.as_slice()),
            _ => None,
        });
    let mut cases = vec![];
    for now in places(&networks.collect::<Vec<_>>(), now) {
        for with in [Factor::Password, Factor::SecondFactor, Factor::Passkey] {
            for signed_in in [None, Some(0)] {
                let with = Some(with);
                cases.push(Case {
                    way: Way::InPerson,
                    now: Now {
                        signed_in,
                        with,
                        ..now
                    },
                });
            }
        }
        cases.extend([Way::ByKey, Way::ForItself].map(|way| Case { way, now }));
    }
    cases
}

/// One address for each set of networks that an address can be in, and none
/// for whoever is in no network. On the line of all addresses such a set can
/// only change where a range begins, or right after its end.
fn places(networks: &[&[Network]], now: Now) -> Vec<Now> {
    let mut found = BTreeMap::from([(vec![false; networks.len()], now)]);
    let ranges = networks.iter().flat_map(|n| n.iter());
    let edges = ranges.map(Network::edges);
    for address in edges
        .flat_map(|(first, next)| [Some(first), next])
        .flatten()
    {
        let inside = |ranges: &&[Network]| ranges.iter().any(|r| r.contains(address));
        let inside: Vec<bool> = networks.iter().map(inside).collect();
        let from = Some(address);
        found.entry(inside).or_insert(Now { from, ..now });
    }
    found.into_values().collect()
}

/// What somebody can do by these rights, case by case.
struct Reach<'a> {
    all: &'a All,
    cases: &'a [Case],
    /// In which cases an action is open for whoever has a role with it. That
    /// depends on the rules alone, so it is the same for all people whom the
    /// same rules name, and for all programs (None): no rule names them.
    open: BTreeMap<(&'a str, Option<Vec<bool>>), Vec<bool>>,
}

impl<'a> Reach<'a> {
    fn new(all: &'a All, cases: &'a [Case]) -> Reach<'a> {
        Reach {
            all,
            cases,
            open: BTreeMap::new(),
        }
    }

    /// Until when, and in which cases.
    fn of(&mut self, who: Asks<'_>, action: &'a str) -> (Option<i64>, Vec<bool>) {
        let nowhere = || (None, vec![false; self.cases.len()]);
        let time = self.cases.first().map_or(0, |c| c.now.time);
        let Some(end) = self.all.end(who, action, time) else {
            return nowhere();
        };
        let named = |sub: &str| {
            let rules = self.all.rights.rules.iter();
            let names = rules.map(|r| match &r.who {
                Whom::People(people) => people.contains(sub),
                _ => false,
            });
            names.collect()
        };
        let named = match who {
            Asks::Person(sub) | Asks::Key(sub) => Some(named(sub)),
            Asks::Program(_) => None,
        };
        let (all, cases) = (self.all, self.cases);
        let open = self.open.entry((action, named));
        let open = open.or_insert_with(|| {
            // The one that decides says what is open.
            let yes = |c: &Case| {
                let who = match (who, c.way) {
                    (Asks::Person(_), Way::InPerson) | (Asks::Program(_), Way::ForItself) => who,
                    (Asks::Person(sub), Way::ByKey) => Asks::Key(sub),
                    _ => return false,
                };
                all.explain(who, action, &c.now, &mut |_| ()).is_yes()
            };
            cases.iter().map(yes).collect()
        });
        if open.contains(&true) {
            (Some(end), open.clone())
        } else {
            nowhere()
        }
    }
}

/// Suspended people count as if they were not, and so does whoever will open an
/// account: they come (back) without anybody weighing it again.
pub(super) fn weigh(before: &State, after: &State, now: Time) -> Effect {
    let (before, after) = (before.widest(), after.widest());
    let nothing = All::default();
    let seconds = now.unix_timestamp();
    let mut effect = Effect::default();
    for new in &after.programs {
        let old = before.programs.iter().find(|p| p.id == new.id);
        let old = old.map(|p| All::of(&before, p, now));
        let (old, new_all) = (old.as_ref().unwrap_or(&nothing), All::of(&after, new, now));
        if *old == new_all {
            continue;
        }
        let one = in_program(&new.id, old, &new_all, seconds);
        if one != InProgram::default() {
            effect.programs.push(one);
        }
    }
    effect
}

fn in_program(id: &str, was: &All, is: &All, now: i64) -> InProgram {
    let mut found = InProgram::default();
    let (old, new) = (&was.rights, &is.rights);
    let level = |r: &Rights, a: &str| r.actions.get(a).map(|a| a.level);
    let manages = |a: &str| {
        [old, new]
            .into_iter()
            .any(|r| level(r, a) == Some(Level::Manage))
    };
    let actions: BTreeSet<&String> = old.actions.keys().chain(new.actions.keys()).collect();
    let people: BTreeSet<&String> = old.people.keys().chain(new.people.keys()).collect();
    let mut all = vec![];
    for sub in people {
        let Ok(person) = Uuid::parse_str(sub) else {
            continue;
        };
        match (old.people.contains_key(sub), new.people.contains_key(sub)) {
            (false, true) => found.let_in.push(person),
            (true, false) => found.shut_out.push(person),
            _ => {}
        }
        all.push((Subject::Person(person), Asks::Person(sub)));
    }
    let programs: BTreeSet<&String> = was.programs.keys().chain(is.programs.keys()).collect();
    let programs = programs.into_iter();
    all.extend(programs.map(|id| (Subject::Program(id.clone()), Asks::Program(id))));
    let cases = cases(&[old, new], now);
    let (mut before, mut after) = (Reach::new(was, &cases), Reach::new(is, &cases));
    let mut have: Vec<(Subject, &String)> = vec![];
    let (mut managed, mut managing) = (false, false);
    for (who, asks) in all {
        for action in &actions {
            let ((had, was), (has, is)) = (before.of(asks, action), after.of(asks, action));
            let person = matches!(who, Subject::Person(_));
            managed |= person && had.is_some() && level(old, action) == Some(Level::Manage);
            managing |= person && has.is_some() && manages(action);
            let one = || (who.clone(), (*action).clone());
            // Whether a key may do it at all is told for itself below.
            let person_only = |r: &Rights| r.actions.get(*action).is_some_and(|a| a.person_only);
            let same_for_keys = person_only(old) == person_only(new);
            let differs = |a: &[bool], b: &[bool]| {
                let mut all = cases.iter().zip(a.iter().zip(b));
                all.any(|(c, (a, b))| (same_for_keys || c.way != Way::ByKey) && *a && !*b)
            };
            let (freer, stricter) = (differs(&is, &was), differs(&was, &is));
            match (had, has) {
                (None, None) => {}
                (None, Some(_)) => found.gains.push(one()),
                (Some(_), None) => found.loses.push(one()),
                (Some(had), Some(has)) => {
                    have.push((who.clone(), action));
                    for (yes, list) in [
                        (has > had, &mut found.longer),
                        (has < had, &mut found.shorter),
                        (freer, &mut found.freer),
                        (stricter, &mut found.stricter),
                    ] {
                        list.extend(yes.then(one));
                    }
                }
            }
            found.manages |= (has > had || freer) && manages(action);
        }
    }
    found.nobody_manages = managed && !managing;
    for action in actions {
        let (Some(was), Some(is)) = (old.actions.get(action), new.actions.get(action)) else {
            continue;
        };
        let who = have.iter().filter(|(_, a)| *a == action);
        let who: Vec<Subject> = who.map(|(who, _)| who.clone()).collect();
        let level = was.level == Level::Manage && is.level < Level::Manage;
        let person_only = was.person_only && !is.person_only;
        for (weaker, what) in [
            (level, Safeguard::Level),
            (person_only, Safeguard::PersonOnly),
        ] {
            if weaker && !who.is_empty() {
                found.manages |= manages(action);
                found.weaker.push(Weaker {
                    action: action.clone(),
                    what,
                    who: who.clone(),
                });
            }
        }
    }
    if found != InProgram::default() {
        found.program = id.to_owned();
    }
    found
}

/// What somebody loses at once by a change, there where they are. What they
/// lose wherever they are is in the effect.
pub(super) fn from_here(before: &State, after: &State, who: Uuid, here: &Now) -> Vec<FromHere> {
    let sub = who.to_string();
    let mut found: Vec<FromHere> = vec![];
    let now = Time::from_unix_timestamp(here.time).unwrap_or(Time::UNIX_EPOCH);
    for new in &after.programs {
        let Ok(old) = before.program(&new.id) else {
            continue;
        };
        let (old, all) = (before.rights(old, now), All::of(after, new, now));
        let new_rights = &all.rights;
        if old.rules == new_rights.rules && old.actions == new_rights.actions {
            continue;
        }
        for action in new_rights.actions.keys() {
            let answer = |r: &Rights| r.check(&Who::person(&sub), action, &[], here);
            let (was, is) = (answer(&old), answer(new_rights));
            let needs = match (&was, &is) {
                (Answer::Yes(_), Answer::Needs { factor, .. }) => Some(*factor),
                (Answer::Yes(_) | Answer::Needs { .. }, Answer::No(_)) => None,
                _ => continue,
            };
            if !all.ever(Asks::Person(&sub), action, here.time) {
                continue;
            }
            let same = |f: &&mut FromHere| f.program == new.id && f.needs == needs;
            match found.iter_mut().find(same) {
                Some(one) => one.actions.push(action.clone()),
                None => found.push(FromHere {
                    program: new.id.clone(),
                    needs,
                    actions: vec![action.clone()],
                }),
            }
        }
    }
    found
}
