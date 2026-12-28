//! Why somebody may do something or not, step by step, from the same code that
//! decides in the program.

use idp_rights::{Answer, By, Needed, Proof, Step};

use super::grant::{Grant, Holder, RoleName};
use super::rule::Met;
use super::state::{NEWCOMER, Person, Program, State, Subject};
use super::weigh::{All, Asks};
use crate::kernel::{Result, Time, Uuid};

/// Where somebody is, and how they signed in. What is not known is not met. The
/// time in it does not matter here: everything is asked for this moment.
pub use idp_rights::Now as Circumstances;

/// The same at a time, and that long after the program heard from idp.
pub(super) fn at(c: &Circumstances, now: Time, heard: i64) -> Circumstances {
    Circumstances {
        time: now.unix_timestamp(),
        heard,
        ..*c
    }
}

/// Through what somebody has a role.
#[derive(Clone, Debug, PartialEq)]
pub struct Through {
    pub role: RoleName,
    /// Who was given it. None: it comes with the program, for everyone.
    pub to: Option<Holder>,
    pub until: Option<Time>,
    pub why: String,
    /// As in `Grant`.
    pub used_at: Option<Time>,
}

/// One step, and whether it is in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    /// The program has heard from idp lately enough; when.
    Fresh(bool, Option<Time>),
    Known(bool),
    /// They may use the program, through these.
    LetIn(Vec<Holder>),
    InPerson(bool),
    /// A role contains it. None: none of theirs.
    Has(Option<Through>),
    /// This rule concerns them; each of its conditions, and whether it is met.
    Rule(Uuid, Vec<(Met, bool)>),
    /// The action asks for this itself.
    Proof(Proof, bool),
}

/// The answer and the way to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Why {
    pub yes: bool,
    /// Not yes, but so once they have signed in again like this.
    pub needs: Option<Needed>,
    pub facts: Vec<Fact>,
    /// The roles that contain it, for whoever wants to change the answer.
    pub roles: Vec<RoleName>,
    /// What they had until lately that would have done.
    pub had: Vec<Grant>,
}

/// What somebody may do in one program.
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub program: String,
    pub let_in: Vec<Holder>,
    pub roles: Vec<Through>,
    /// What they can do in one case or another.
    pub actions: Vec<String>,
    pub limits: Vec<Limit>,
}

/// What a rule stands in the way of, for one person.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub rule: Uuid,
    pub actions: Vec<String>,
}

impl Through {
    fn grant(g: &Grant) -> Through {
        Through {
            role: g.role.clone(),
            to: Some(g.to.clone()),
            until: g.until,
            why: g.why.clone(),
            used_at: g.used_at,
        }
    }
}

impl Subject {
    /// Its name in the rights.
    fn name(&self) -> String {
        match self {
            Subject::Person(id) => id.to_string(),
            Subject::Program(id) => id.clone(),
        }
    }

    /// Asks for itself, by this name.
    fn asks<'a>(&self, name: &'a str) -> Asks<'a> {
        match self {
            Subject::Person(_) => Asks::Person(name),
            Subject::Program(_) => Asks::Program(name),
        }
    }
}

impl State {
    /// All roles that somebody has in a program, what was given to them first.
    pub fn roles_of(&self, p: &Program, who: &Subject, now: Time) -> Vec<Through> {
        let theirs = |g: &&Grant| g.holds(now) && self.reaches(&g.to, who);
        let mut grants: Vec<&Grant> = p.grants.iter().filter(theirs).collect();
        grants.sort_by_key(|g| (&g.to, g.given_at));
        let given = grants.into_iter().map(Through::grant);
        let person = matches!(who, Subject::Person(_));
        let in_it = person && self.let_in(p, who, now).next().is_some();
        let roles = p.catalogue.accepted().filter(|_| in_it).map(|m| &m.roles);
        let everyone = roles.into_iter().flatten().filter(|r| r.everyone);
        let everyone = everyone.map(|r| Through {
            role: RoleName::Program(r.name.clone()),
            to: None,
            until: None,
            why: String::new(),
            used_at: None,
        });
        given.chain(everyone).collect()
    }

    /// What somebody may do in every program that lets them in.
    pub fn results(&self, who: &Subject, now: Time) -> Vec<Results> {
        let open = match who {
            Subject::Person(id) => self.person(*id).is_some_and(|p| p.open),
            Subject::Program(id) => self.program(id).is_ok(),
        };
        let programs = self.programs.iter().filter(|_| open).map(|p| {
            let all = All::of(self, p, now);
            let (name, time) = (who.name(), now.unix_timestamp());
            let asks = who.asks(&name);
            let may = |a: &&String| all.ever(asks, a, time);
            let mut limited: Vec<Limit> = vec![];
            for action in all.rights.actions.keys() {
                let rules = all.limits(asks, action, time).into_iter();
                for rule in rules.filter_map(|r| Uuid::parse_str(&r.id).ok()) {
                    match limited.iter_mut().find(|l| l.rule == rule) {
                        Some(l) => l.actions.push(action.clone()),
                        None => limited.push(Limit {
                            rule,
                            actions: vec![action.clone()],
                        }),
                    }
                }
            }
            Results {
                program: p.id.clone(),
                let_in: self.let_in(p, who, now).collect(),
                roles: self.roles_of(p, who, now),
                actions: all.rights.actions.keys().filter(may).cloned().collect(),
                limits: limited,
            }
        });
        programs.filter(|r| !r.let_in.is_empty()).collect()
    }

    /// What whoever is in a group can do in the programs where the group is
    /// for something.
    pub fn results_of_group(&self, group: Uuid, now: Time) -> Vec<Results> {
        let mut with = self.clone();
        with.people.push(Person {
            id: NEWCOMER,
            name: String::new(),
            open: true,
            admin: false,
        });
        let its = with.groups.iter_mut().filter(|g| g.id == group);
        its.for_each(|g| g.members.extend([NEWCOMER]));
        let mut all = with.results(&Subject::Person(NEWCOMER), now);
        all.retain(|r| r.let_in.contains(&Holder::Group(group)));
        all
    }

    /// Why somebody can or cannot do something: in person, by a key that has all
    /// rights of its owner, or as a program does it for itself.
    pub fn why(
        &self,
        (program, who, action): (&str, &Subject, &str),
        (by_key, c): (bool, &Circumstances),
        now: Time,
    ) -> Result<Why> {
        let p = self.program(program)?;
        let all = All::of(self, p, now);
        let name = who.name();
        let asks = match who.asks(&name) {
            Asks::Person(owner) if by_key => Asks::Key(owner),
            asks => asks,
        };
        let heard = p.heard.as_ref().map(|h| h.at);
        let age = heard.map_or(i64::MAX, |at| (now - at).whole_seconds().max(0));
        let mut facts = vec![];
        let answer = all.explain(asks, action, &at(c, now, age), &mut |step| {
            facts.extend(match step {
                Step::Fresh(ok) => Some(Fact::Fresh(ok, heard)),
                Step::Known(ok) => Some(Fact::Known(ok)),
                Step::LetIn(_) => Some(Fact::LetIn(self.let_in(p, who, now).collect())),
                Step::InPerson(ok) => Some(Fact::InPerson(ok)),
                Step::Has(by) => Some(Fact::Has(by.and_then(|by| self.through(p, &by)))),
                Step::Rule(rule, met) => self.met(p, &rule.id, &met),
                Step::Proof(proof, ok) => Some(Fact::Proof(proof, ok)),
                // These cannot come up yet: idp takes no things in a manifest,
                // and asks here for keys that may do all.
                Step::Asked(_) | Step::InKey(_) => None,
            });
        });
        let own = p.own_roles.iter().filter(|r| r.gone_at.is_none());
        let own = own.map(|r| RoleName::Own(r.id));
        let manifest = p.catalogue.accepted().into_iter();
        let all = manifest.flat_map(|m| &m.roles);
        let all = all.map(|r| RoleName::Program(r.name.clone())).chain(own);
        let contains = |role: &RoleName| p.role_actions(role, now).contains(action);
        let over = |g: &&Grant| !g.holds(now) && self.reaches(&g.to, who) && contains(&g.role);
        Ok(Why {
            yes: matches!(answer, Answer::Yes(_)),
            needs: match answer {
                Answer::Needs { factor, .. } => Some(factor),
                _ => None,
            },
            facts,
            roles: all.filter(contains).collect(),
            had: p.grants.iter().filter(over).cloned().collect(),
        })
    }

    /// Which conditions of a rule are met. Those that cannot be met in this
    /// program were not even asked.
    fn met(&self, p: &Program, rule: &str, met: &[bool]) -> Option<Fact> {
        let rule = self.rule(Uuid::parse_str(rule).ok()?)?;
        let mut met = met.iter();
        let all = self.conditions(p, rule).into_iter().map(|(one, asked)| {
            let met = asked.and_then(|_| met.next()).copied().unwrap_or(false);
            (one, met)
        });
        Some(Fact::Rule(rule.id, all.collect()))
    }

    fn through(&self, p: &Program, by: &By) -> Option<Through> {
        match by {
            By::Everyone(role) => Some(Through {
                role: RoleName::Program(role.clone()),
                to: None,
                until: None,
                why: String::new(),
                used_at: None,
            }),
            By::Grant(id) => {
                let grant = p.grants.iter().find(|g| g.id.to_string() == *id)?;
                Some(Through::grant(grant))
            }
        }
    }
}
