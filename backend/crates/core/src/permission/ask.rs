//! A program asks "may X do Y?" instead of looking into its copy of the rights
//! (AuthZEN). The answer comes from the same code that decides in the others.

use std::collections::BTreeMap;

use idp_rights::{Answer, Key, Needed, Reason, Rights, Thing, Who};

use super::Service;
use super::explain::{Circumstances, at};
use super::state::{Program, State};
use crate::kernel::{Result, TenantId, Time, Uuid};

/// Who wants to do it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker<'a> {
    /// By the `sub` of their ID token.
    Person(&'a str),
    Key(Uuid),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question<'a> {
    pub who: Asker<'a>,
    pub action: &'a str,
    /// The thing and what it lies in, the nearest first; none: the whole program.
    pub things: Vec<Thing>,
    pub circumstances: Circumstances,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Yes,
    /// So, once they have signed in again like this; and the rule that asks.
    Needs(Needed, Option<String>),
    /// Why not, in one word, and the rule that says so.
    No(&'static str, Option<String>),
}

/// The rights of one program at one moment, to be asked.
#[derive(Clone, Debug)]
pub struct Answers {
    pub rights: Rights,
    /// The keys that work there: whose they are, and what they were made for.
    pub keys: BTreeMap<Uuid, (String, Vec<String>)>,
    pub now: Time,
}

impl Answers {
    fn of(state: &State, p: &Program, now: Time) -> Answers {
        let rights = state.rights(p, now);
        let keys = state.keys.iter().filter(|k| k.holds(now));
        let keys = keys.filter_map(|k| {
            let owner = k.owner.to_string();
            let actions = k.actions(p, now)?.into_iter().collect();
            let let_in = rights.people.contains_key(&owner);
            let_in.then_some((k.id, (owner, actions)))
        });
        Answers {
            keys: keys.collect(),
            rights,
            now,
        }
    }

    pub fn to(&self, q: &Question<'_>) -> Verdict {
        // idp is never away from itself.
        let now = at(&q.circumstances, self.now, 0);
        let check = |who: Who<'_>| self.rights.check(&who, q.action, &q.things, &now);
        verdict(match q.who {
            Asker::Person(sub) => check(Who::person(sub)),
            Asker::Key(id) => {
                let Some((owner, actions)) = self.keys.get(&id) else {
                    return Verdict::No("unknown_key", None);
                };
                let actions: Vec<&str> = actions.iter().map(String::as_str).collect();
                check(Who::key(owner, Key::Only(&actions)))
            }
        })
    }
}

fn verdict(a: Answer) -> Verdict {
    let reason = match a {
        Answer::Yes(_) => return Verdict::Yes,
        Answer::Needs { factor, rule } => return Verdict::Needs(factor, rule),
        Answer::No(reason) => reason,
    };
    let word = match &reason {
        Reason::Away => "away",
        Reason::Unknown => "unknown",
        Reason::Mistake => "mistake",
        Reason::NotLetIn => "not_let_in",
        Reason::PersonOnly => "person_only",
        Reason::Key => "key",
        Reason::Missing => "missing",
        Reason::OtherRole => "other_role",
        Reason::Rule(_) => "rule",
        Reason::Proof => "proof",
    };
    let rule = match reason {
        Reason::Rule(id) => Some(id),
        _ => None,
    };
    Verdict::No(word, rule)
}

impl Service {
    /// All that a program needs to be told whether somebody may do something in
    /// it. It asks about itself only.
    pub async fn answers(&self, t: TenantId, program: &str) -> Result<Answers> {
        let state = self.state(t).await?;
        Ok(Answers::of(&state, state.program(program)?, (self.now)()))
    }
}
