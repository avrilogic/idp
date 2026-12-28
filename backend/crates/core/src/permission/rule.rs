//! Rules take away what roles allow (docu/permissions.md, "Rules"): who, what,
//! where, and unless. And networks, which rules name.

use std::collections::BTreeSet;
use std::fmt;

use idp_rights::{Condition, Factor, Level, What};

use super::explain::Circumstances;
use super::grant::{Holder, line};
use super::state::{Program, Stamp, State, Subject, gone};
use super::weigh::{All, Asks};
use crate::kernel::{Kind, Result, Time, Uuid, refusal};

/// More cannot be read by anybody.
const MAX_RULES: usize = 100;
const MAX_NETWORKS: usize = 50;
const MAX_RANGES: usize = 20;
const MAX_NAME: usize = 80;
/// "Lately", in seconds: as an action means it that asks for a proof.
const LATELY: i64 = 15 * 60;

/// One sentence that holds in programs.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: Uuid,
    pub is: Sentence,
    /// None: on the command line.
    pub made_by: Option<Uuid>,
    pub made_at: Time,
}

/// Whom this concerns may not do that there, unless one of these is met.
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub name: String,
    pub who: Whom,
    pub what: What,
    /// None: all, also those that come later.
    pub programs: Option<BTreeSet<String>>,
    pub unless: Unless,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Whom {
    /// In person or by a key.
    Everybody,
    /// These people, and whoever is in these groups.
    These(BTreeSet<Holder>),
    /// Keys and agents, not their owners in person; and programs that work for
    /// themselves: whatever has nobody in front of it.
    Keys,
}

/// One of these is enough. Nothing: never.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unless {
    pub networks: BTreeSet<Uuid>,
    pub with: Option<Factor>,
    /// Signed in within the last 15 minutes.
    pub lately: bool,
}

/// One condition, as a page names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Met {
    Network(Uuid),
    With(Factor),
    Lately,
}

/// Addresses that have a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub id: Uuid,
    pub name: String,
    pub ranges: Vec<idp_rights::Network>,
}

impl Unless {
    pub fn all(&self) -> impl Iterator<Item = Met> + '_ {
        let networks = self.networks.iter().map(|id| Met::Network(*id));
        let with = self.with.map(Met::With);
        networks
            .chain(with)
            .chain(self.lately.then_some(Met::Lately))
    }
}

/// For the log: everything that the rule says, with ids and not with names.
impl fmt::Display for Sentence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let who = match &self.who {
            Whom::Everybody => "everybody".to_owned(),
            Whom::Keys => "keys".to_owned(),
            Whom::These(all) => joined(all),
        };
        let what = match &self.what {
            What::Everything => "everything".to_owned(),
            What::From(level) => format!("level:{}", super::manifest::level_word(*level)),
            What::Actions(all) => joined(all),
        };
        let programs = match &self.programs {
            None => "all programs".to_owned(),
            Some(all) => joined(all),
        };
        let unless = self.unless.all().map(|met| match met {
            Met::Network(id) => format!("network:{id}"),
            Met::With(Factor::Passkey) => "passkey".to_owned(),
            Met::With(_) => "second_factor".to_owned(),
            Met::Lately => "lately".to_owned(),
        });
        let unless: Vec<String> = unless.collect();
        let unless = match unless.join(" or ") {
            none if none.is_empty() => "never".to_owned(),
            some => format!("unless {some}"),
        };
        write!(f, "{who}; {what}; {programs}; {unless}; {}", self.name)
    }
}

fn joined<T: ToString>(all: &BTreeSet<T>) -> String {
    let all: Vec<String> = all.iter().map(ToString::to_string).collect();
    all.join(" ")
}

impl Network {
    /// Reads what somebody typed: a range, or one address.
    pub fn read_range(text: &str) -> Result<idp_rights::Network> {
        let text = text.trim();
        let whole = match (text.contains('/'), text.contains(':')) {
            (true, _) => text.to_owned(),
            (false, true) => format!("{text}/128"),
            (false, false) => format!("{text}/32"),
        };
        whole.parse().map_err(|e| {
            let shown: String = text.chars().take(60).filter(|c| !c.is_control()).collect();
            refusal(Kind::Invalid, format!("“{shown}” is {e}"))
        })
    }

    /// Whether somebody is there.
    pub fn is_around(&self, c: &Circumstances) -> bool {
        let inside = |a| self.ranges.iter().any(|r| r.contains(a));
        c.from.is_some_and(inside)
    }

    /// Puts somebody there, for a question about them.
    pub fn around(&self, c: Circumstances) -> Circumstances {
        let from = self.ranges.first().map(|r| r.edges().0);
        Circumstances { from, ..c }
    }

    /// For the log.
    pub(super) fn in_words(&self) -> String {
        let ranges: Vec<String> = self.ranges.iter().map(ToString::to_string).collect();
        format!("network:{} {}; {}", self.id, ranges.join(" "), self.name)
    }
}

impl Rule {
    /// Whether it holds in this program at all.
    pub fn is_about(&self, program: &str) -> bool {
        let programs = self.is.programs.as_ref();
        programs.is_none_or(|all| all.contains(program))
    }

    pub(super) fn in_words(&self) -> String {
        format!("rule:{} {}", self.id, self.is)
    }
}

impl State {
    pub fn rule(&self, id: Uuid) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    pub fn network(&self, id: Uuid) -> Option<&Network> {
        self.networks.iter().find(|n| n.id == id)
    }

    /// What of its conditions can be met in a program. Where nobody has said
    /// that the program knows where people are, no network counts (T42).
    pub fn conditions(&self, p: &Program, rule: &Rule) -> Vec<(Met, Option<Condition>)> {
        let one = |met: Met| {
            let condition = match met {
                Met::Network(id) => {
                    let network = self.network(id).filter(|_| p.knows_where);
                    network.map(|n| Condition::Network(n.ranges.clone()))
                }
                Met::With(factor) => Some(Condition::With(factor)),
                Met::Lately => Some(Condition::Within(LATELY)),
            };
            (met, condition)
        };
        rule.is.unless.all().map(one).collect()
    }

    /// The rules of a program, as it evaluates them.
    pub(super) fn rules_of(&self, p: &Program) -> Vec<idp_rights::Rule> {
        let about = self.rules.iter().filter(|r| r.is_about(&p.id));
        let mut all: Vec<_> = about
            .map(|rule| idp_rights::Rule {
                id: rule.id.to_string(),
                who: match &rule.is.who {
                    Whom::Everybody => idp_rights::Whom::Everybody,
                    Whom::Keys => idp_rights::Whom::Keys,
                    Whom::These(all) => {
                        let theirs = |p: &&super::Person| {
                            let who = Subject::Person(p.id);
                            all.iter().any(|h| self.reaches(h, &who))
                        };
                        // Whoever has no rights here is not named here either.
                        let open = self.people.iter().filter(|p| p.open).filter(theirs);
                        idp_rights::Whom::People(open.map(|p| p.id.to_string()).collect())
                    }
                },
                what: rule.is.what.clone(),
                unless: {
                    let all = self.conditions(p, rule).into_iter();
                    all.filter_map(|(_, condition)| condition).collect()
                },
            })
            .collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    }

    pub(super) fn set_rule(&mut self, id: Option<Uuid>, is: &Sentence, s: Stamp) -> Result<()> {
        let before = match id {
            Some(id) => Some(self.rule(id).ok_or_else(|| gone("rule"))?.clone()),
            None => None,
        };
        let is = self.clean(is, before.as_ref())?;
        if before.is_none() && self.rules.len() >= MAX_RULES {
            let text = format!("at most {MAX_RULES} rules");
            return Err(refusal(Kind::Precondition, text));
        }
        let rule = Rule {
            id: id.unwrap_or(s.id),
            is,
            made_by: before.as_ref().map_or(s.by, |b| b.made_by),
            made_at: before.as_ref().map_or(s.now, |b| b.made_at),
        };
        match self.rules.iter_mut().find(|r| r.id == rule.id) {
            Some(there) => *there = rule,
            None => self.rules.push(rule),
        }
        Ok(())
    }

    /// What a rule says, if it can be said.
    fn clean(&self, is: &Sentence, before: Option<&Rule>) -> Result<Sentence> {
        let invalid = |text: &str| Err(refusal(Kind::Invalid, text));
        let name = line(&is.name, 1, MAX_NAME, "the name")?;
        let same = |r: &&Rule| r.is.name.to_lowercase() == name.to_lowercase();
        let others = self
            .rules
            .iter()
            .filter(|r| Some(r.id) != before.map(|b| b.id));
        if others.into_iter().any(|r| same(&r)) {
            return Err(refusal(
                Kind::Exists,
                format!("there is already a rule {name}"),
            ));
        }
        if let Whom::These(all) = &is.who {
            let named = |h: &Holder| matches!(h, Holder::Person(_) | Holder::Group(_));
            if all.is_empty() || !all.iter().all(named) {
                return invalid("choose at least one group or person");
            }
            all.iter().try_for_each(|h| self.check_holder(h))?;
        }
        if is.programs.as_ref().is_some_and(BTreeSet::is_empty) {
            return invalid("choose at least one program");
        }
        for id in is.programs.iter().flatten() {
            self.program(id)?;
        }
        let what = match &is.what {
            // Everything reads at least.
            What::From(Level::Read) => What::Everything,
            What::Actions(actions) => {
                let mut programs = is.programs.iter().flatten();
                let (Some(program), None) = (programs.next(), programs.next()) else {
                    return invalid("chosen actions are those of one program");
                };
                if actions.is_empty() {
                    return invalid("choose at least one thing that can be done");
                }
                let catalogue = self.program(program)?.catalogue.accepted();
                let had = |a: &String| {
                    before.is_some_and(
                        |b| matches!(&b.is.what, What::Actions(all) if all.contains(a)),
                    )
                };
                let known =
                    |a: &&String| catalogue.is_some_and(|m| m.action(a).is_some()) || had(a);
                if let Some(a) = actions.iter().find(|a| !known(a)) {
                    let text = format!("there is no action {a} any more; load the page again");
                    return Err(refusal(Kind::Conflict, text));
                }
                is.what.clone()
            }
            other => other.clone(),
        };
        for id in &is.unless.networks {
            self.network(*id).ok_or_else(|| gone("network"))?;
        }
        if is.who == Whom::Keys && (is.unless.with.is_some() || is.unless.lately) {
            return invalid("a key never signs in; it can only be in a network");
        }
        // Everybody has signed in with a password at least.
        if is.unless.with == Some(Factor::Password) {
            return invalid("choose a second factor or a passkey");
        }
        Ok(Sentence {
            name,
            what,
            ..is.clone()
        })
    }

    pub(super) fn remove_rule(&mut self, id: Uuid) -> Result<()> {
        self.rule(id).ok_or_else(|| gone("rule"))?;
        self.rules.retain(|r| r.id != id);
        Ok(())
    }

    pub(super) fn set_network(
        &mut self,
        id: Option<Uuid>,
        name: &str,
        ranges: &[idp_rights::Network],
        s: Stamp,
    ) -> Result<()> {
        if let Some(id) = id {
            self.network(id).ok_or_else(|| gone("network"))?;
        }
        let name = line(name, 1, MAX_NAME, "the name")?;
        let mut others = self.networks.iter().filter(|n| Some(n.id) != id);
        if others.any(|n| n.name.to_lowercase() == name.to_lowercase()) {
            let text = format!("there is already a network {name}");
            return Err(refusal(Kind::Exists, text));
        }
        if ranges.is_empty() || ranges.len() > MAX_RANGES {
            let text = format!("a network has 1 to {MAX_RANGES} ranges of addresses");
            return Err(refusal(Kind::Invalid, text));
        }
        if id.is_none() && self.networks.len() >= MAX_NETWORKS {
            let text = format!("at most {MAX_NETWORKS} networks");
            return Err(refusal(Kind::Precondition, text));
        }
        let network = Network {
            id: id.unwrap_or(s.id),
            name,
            ranges: ranges.to_vec(),
        };
        match self.networks.iter_mut().find(|n| n.id == network.id) {
            Some(there) => *there = network,
            None => self.networks.push(network),
        }
        Ok(())
    }

    /// A rule that lost its network would say "never" where it said "unless
    /// from home".
    pub(super) fn remove_network(&mut self, id: Uuid) -> Result<()> {
        self.network(id).ok_or_else(|| gone("network"))?;
        let uses = |r: &&Rule| r.is.unless.networks.contains(&id);
        if let Some(rule) = self.rules.iter().find(uses) {
            let text = format!("the rule “{}” names this network", rule.is.name);
            return Err(refusal(Kind::Precondition, text));
        }
        self.networks.retain(|n| n.id != id);
        Ok(())
    }

    /// Whom a rule takes something from today, in person: whoever has a role
    /// with something that it concerns.
    pub fn concerned(&self, rule: &Rule, now: Time) -> BTreeSet<Uuid> {
        let mut found = BTreeSet::new();
        for p in self.programs.iter().filter(|p| rule.is_about(&p.id)) {
            let id = rule.id.to_string();
            let all = All::of(self, p, now);
            let person = |p: &&super::Person| {
                let sub = p.id.to_string();
                let limits = |action| all.limits(Asks::Person(&sub), action, now.unix_timestamp());
                let mut actions = all.rights.actions.keys();
                actions.any(|action| limits(action).iter().any(|r| r.id == id))
            };
            let people = self.people.iter().filter(person);
            found.extend(people.map(|p| p.id));
        }
        found
    }
}
