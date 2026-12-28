//! What somebody may do inside a program (docu/permissions.md).
//!
//! A program says in a [`Manifest`] what can be done in it. An administrator
//! gives roles. From both comes the [`Bundle`] that the program fetches, and
//! with it decides by itself, by the code of `idp_rights`. The same code
//! explains here, and weighs every change before it counts.

mod ask;
mod bundle;
mod catalogue;
mod explain;
mod grant;
mod manifest;
mod node;
mod ports;
mod rule;
mod state;
#[cfg(test)]
mod tests;
mod weigh;

use std::sync::Arc;

use crate::kernel::{
    By, Clock, Duration, Ids, Kind, Origin, Result, TenantId, Time, Uuid, refusal,
};

pub use ask::{Answers, Asker, Question, Verdict};
pub use bundle::{Bundle, FIRST_FORMAT};
pub use catalogue::{Catalogue, Failed, RETIRED_LENGTH, Retired, Waiting};
pub use explain::{Circumstances, Fact, Limit, Results, Through, Why};
pub use grant::{Grant, Holder, OwnRole, RoleName};
pub use idp_rights::{Factor, Needed, Thing, What};
pub use manifest::{Action, Level, Manifest, Mistake, Proof, Role};
pub use node::Node;
pub use ports::{Changed, Difference, Made, Store, Told};
pub use rule::{Met, Network, Rule, Sentence, Unless, Whom};
pub use state::{
    Access, At, Change, Give, Group, Heard, Key, KeyLimit, Mode, NEWCOMER, Person, Program,
    PublicKey, State, Subject,
};
pub use weigh::{Can, Effect, FromHere, InProgram, Safeguard, Weaker};

use catalogue::Compared;
use state::Stamp;

/// How often a manifest is weighed until rights stay as they are for a moment.
const TRIES: usize = 10;

/// The use cases of rights.
pub struct Service {
    pub store: Arc<dyn Store>,
    /// Tells two texts apart.
    pub hash: fn(&str) -> Vec<u8>,
    pub now: Clock,
    pub new_id: Ids,
}

/// What a change would do, and for which state that is true.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub before: State,
    pub after: State,
    pub effect: Effect,
    /// What the people whom it concerns can do with and without it, by what
    /// remains.
    pub stays: Vec<Stay>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stay {
    pub program: String,
    pub who: Subject,
    pub action: String,
    pub by: Through,
}

/// What became of a manifest.
#[derive(Clone, Debug, PartialEq)]
pub enum Received {
    Accepted(i64),
    /// Somebody would get more; the one of this version goes on.
    Waiting(i64, Option<i64>),
    /// Lower than the one that counts.
    Older(i64, i64),
    /// The same version said something else before.
    OtherContent,
    /// The program runs this software.
    OtherSoftware(String),
    Refused(Vec<Mistake>),
}

/// What a program gets that asks for its rights.
#[derive(Clone, Debug, PartialEq)]
pub enum Fetched {
    New(String),
    /// It has what there is.
    Same(At),
    /// No manifest counts yet.
    Nothing,
}

impl Service {
    pub async fn state(&self, t: TenantId) -> Result<State> {
        self.store.state(t, (self.now)()).await
    }

    /// Says what a change would do. Changes nothing.
    pub async fn weigh(&self, t: TenantId, change: &Change) -> Result<Preview> {
        self.preview(self.state(t).await?, change)
    }

    /// The same for a state that is known.
    pub fn preview(&self, before: State, change: &Change) -> Result<Preview> {
        let now = (self.now)();
        let stamp = Stamp {
            by: None,
            now,
            id: NEWCOMER,
        };
        let after = before.after(change, stamp)?;
        Ok(Preview {
            effect: weigh::weigh(&before, &after, now),
            stays: stays(&before, &after, change, now),
            before,
            after,
        })
    }

    /// Makes a change to roles. Whether the administrator had to confirm it was
    /// decided before, by `weigh`, for the state whose number `by` carries.
    pub async fn change(&self, t: TenantId, by: &Origin, change: &Change) -> Result<()> {
        let action = action(change).ok_or_else(|| {
            let text = "groups and access are changed where they belong";
            refusal(Kind::Precondition, text)
        })?;
        let now = (self.now)();
        let before = self.store.state(t, now).await?;
        if by.seen.is_some_and(|seen| seen != before.number) {
            return Err(refusal(
                Kind::Conflict,
                "rights were changed in the meantime; look at it again",
            ));
        }
        let stamp = Stamp {
            by: match by.by {
                By::Person(id) => Some(id),
                _ => None,
            },
            now,
            id: (self.new_id)(),
        };
        let after = before.after(change, stamp)?;
        let effect = weigh::weigh(&before, &after, now).in_words();
        if before == after {
            // Somebody wants what is there already.
            return Ok(());
        }
        let program = before.new_programs(&after).next();
        let (kind, id) = match change {
            Change::SetRule { id, .. } => ("rule", id.unwrap_or(stamp.id).to_string()),
            Change::RemoveRule(id) => ("rule", id.to_string()),
            Change::SetNetwork { id, .. } => ("network", id.unwrap_or(stamp.id).to_string()),
            Change::RemoveNetwork(id) => ("network", id.to_string()),
            _ => (
                "client",
                program.map(|(p, _)| p.id.clone()).unwrap_or_default(),
            ),
        };
        let seen = Origin {
            seen: Some(before.number),
            ..by.clone()
        };
        let mut note = seen.note(now, action, kind, &id);
        let words = |s: &State, p: Option<&Program>| match change {
            Change::SetRule { .. } | Change::RemoveRule(_) => {
                let mut rules = s.rules.iter();
                rules.find(|r| r.id.to_string() == id).map(Rule::in_words)
            }
            Change::SetNetwork { .. } | Change::RemoveNetwork(_) => {
                let mut networks = s.networks.iter();
                networks
                    .find(|n| n.id.to_string() == id)
                    .map(Network::in_words)
            }
            _ => described(p?, change, now),
        };
        note.before = words(&before, program.map(|(old, _)| old));
        let new = words(&after, program.map(|(_, new)| new));
        note.after = Some(
            new.into_iter()
                .chain([effect])
                .collect::<Vec<_>>()
                .join("; "),
        );
        self.store.save(t, &before, &after, &note).await
    }

    /// What somebody could do no more at once after a change, there where they
    /// are and as they signed in.
    pub fn from_here(&self, preview: &Preview, who: Uuid, c: &Circumstances) -> Vec<FromHere> {
        let here = explain::at(c, (self.now)(), 0);
        weigh::from_here(&preview.before, &preview.after, who, &here)
    }

    /// Leaves a manifest waiting, without asking again.
    pub async fn put_off(&self, t: TenantId, by: &Origin, program: &str) -> Result<()> {
        let now = (self.now)();
        let before = self.store.state(t, now).await?;
        let mut after = before.clone();
        if !after.program_mut(program)?.catalogue.put_off() {
            return Ok(());
        }
        let note = by.note(now, "manifest.put_off", "client", program);
        self.store.save(t, &before, &after, &note).await
    }

    /// Takes the manifest that a program sent. It counts at once, unless
    /// somebody gets more by it.
    pub async fn receive(
        &self,
        t: TenantId,
        (program, address): (&str, &str),
        manifest: &Node,
    ) -> Result<Received> {
        // Of two that start at the same time, one comes second and looks again.
        for _ in 0..TRIES {
            match self.receive_once(t, (program, address), manifest).await {
                Err(e) if e.kind() == Some(Kind::Conflict) => {}
                done => return done,
            }
        }
        Err(refusal(
            Kind::Conflict,
            "rights are being changed; send it again",
        ))
    }

    async fn receive_once(
        &self,
        t: TenantId,
        (program, address): (&str, &str),
        manifest: &Node,
    ) -> Result<Received> {
        let now = (self.now)();
        let before = self.store.state(t, now).await?;
        let old = before.program(program)?;
        let idp = Origin {
            seen: Some(before.number),
            ..Origin::new(By::Clockwork, address)
        };
        let mut after = before.clone();
        let read = match Manifest::read(manifest) {
            Ok(read) => read,
            Err(mistakes) => {
                let new = after.program_mut(program)?;
                if new.catalogue.fail(mistakes.clone(), now) {
                    let mut note = idp.note(now, "manifest.refuse", "client", program);
                    note.after = Some(format!("{} mistakes", mistakes.len()));
                    self.store.save(t, &before, &after, &note).await?;
                }
                return Ok(Received::Refused(mistakes));
            }
        };
        let counts = old.catalogue.accepted();
        let accepted = counts.map(|m| m.version);
        let version = read.version;
        match (old.catalogue.compare(&read), counts) {
            (Compared::Counts, _) => return Ok(Received::Accepted(version)),
            (Compared::Older, Some(c)) => return Ok(Received::Older(version, c.version)),
            (Compared::OtherSoftware, Some(c)) => {
                return Ok(Received::OtherSoftware(c.software.clone()));
            }
            (Compared::OtherContent, _) => return Ok(Received::OtherContent),
            // What waits may give nobody anything any more, so it is weighed
            // again like a new one.
            _ => {}
        }
        let waits = old.catalogue.compare(&read) == Compared::Waits;
        after.accept(program, read.clone(), now)?;
        let effect = weigh::weigh(&before, &after, now);
        let (action, received) = if effect.gives() {
            if waits {
                return Ok(Received::Waiting(version, accepted));
            }
            after = before.clone();
            after.program_mut(program)?.catalogue.wait(read, now);
            ("manifest.wait", Received::Waiting(version, accepted))
        } else {
            ("manifest.accept", Received::Accepted(version))
        };
        let mut note = idp.note(now, action, "client", program);
        note.before = accepted.map(|v| format!("version {v}"));
        note.after = Some(format!("version {version}; {}", effect.in_words()));
        self.store.save(t, &before, &after, &note).await?;
        Ok(received)
    }

    /// The rights of a program, if it does not have them already. `issuer` is the
    /// address of idp, by which other programs name this one.
    pub async fn fetch(
        &self,
        (t, issuer): (TenantId, &str),
        program: &str,
        told: Told,
    ) -> Result<Fetched> {
        let now = (self.now)();
        let make = |state: &State| Ok(self.make(state, state.program(program)?, now));
        let made = self.store.bundle(t, program, (told, now), &make).await?;
        Ok(match made {
            None => Fetched::Nothing,
            Some((at, _)) if told.has == Some(at) => Fetched::Same(at),
            Some((at, bundle)) => Fetched::New(bundle.text(at, told.reads, issuer)),
        })
    }

    /// Notes that these programs did something in this one by a role of theirs.
    pub async fn used(&self, t: TenantId, program: &str, by: &[&str]) -> Result<()> {
        if by.is_empty() {
            return Ok(());
        }
        self.store.used(t, program, by, (self.now)()).await
    }

    fn make(&self, state: &State, p: &Program, now: Time) -> Option<Made> {
        let bundle = Bundle::of(state, p, now)?;
        let hash = (self.hash)(&bundle.content());
        Some(Made { bundle, hash })
    }

    /// Whether a program has its rights as they are now.
    pub fn arrived(&self, state: &State, p: &Program) -> bool {
        let made = self.make(state, p, (self.now)());
        p.heard
            .as_ref()
            .zip(made)
            .is_some_and(|(heard, made)| heard.has == Some(heard.is) && heard.hash == made.hash)
    }

    /// Runs once a minute.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        let now = (self.now)();
        // Longer than a minute: one run may have failed.
        let since = now - Duration::hours(1);
        self.store.end_what_is_over(t, since, now).await
    }
}

/// How the log calls a change. None: that is changed elsewhere, and only
/// weighed here.
fn action(change: &Change) -> Option<&'static str> {
    match change {
        Change::Give(_) => Some("role.give"),
        Change::Take(_) => Some("role.take"),
        Change::SetOwnRole { .. } => Some("own_role.set"),
        Change::RemoveOwnRole(_) => Some("own_role.remove"),
        Change::Accept { .. } => Some("manifest.allow"),
        Change::SetRule { .. } => Some("rule.set"),
        Change::RemoveRule(_) => Some("rule.remove"),
        Change::SetNetwork { .. } => Some("network.set"),
        Change::RemoveNetwork(_) => Some("network.remove"),
        Change::KnowsWhere { .. } => Some("client.knows_where"),
        _ => None,
    }
}

/// What a change is about, as it is in this program: for the log. It begins
/// with an id, by which a restore finds what was ended after the backup.
fn described(p: &Program, change: &Change, now: Time) -> Option<String> {
    let grant = |g: &Grant| {
        let title = p.role_title(&g.role).unwrap_or("a role that is gone");
        let until = g.until.map(|end| format!(" until {}", end.date()));
        let why = Some(&g.why).filter(|w| !w.is_empty());
        let why = why.map(|w| format!(" ({w})"));
        let (until, why) = (until.unwrap_or_default(), why.unwrap_or_default());
        format!("grant:{} {title} for {}{until}{why}", g.id, g.to)
    };
    let own = |r: &OwnRole| {
        let actions: Vec<&str> = r.actions.iter().map(String::as_str).collect();
        format!("own_role:{} {}; {}", r.id, actions.join(" "), r.name)
    };
    match change {
        Change::Give(give) => {
            let same = |g: &&Grant| g.holds(now) && (&g.role, &g.to) == (&give.role, &give.to);
            p.grants.iter().find(same).map(grant)
        }
        Change::Take(id) => {
            let it = |g: &&Grant| g.id == *id && g.holds(now);
            p.grants.iter().find(it).map(grant)
        }
        Change::SetOwnRole { id: Some(id), .. } | Change::RemoveOwnRole(id) => {
            p.own_role(*id).map(own)
        }
        Change::SetOwnRole { id: None, name, .. } => {
            let it = |r: &&OwnRole| r.gone_at.is_none() && r.name == name.trim();
            p.own_roles.iter().find(it).map(own)
        }
        Change::Accept { .. } => {
            let accepted = p.catalogue.accepted();
            accepted.map(|m| format!("version {}", m.version))
        }
        Change::KnowsWhere { .. } => {
            let words = ["no network counts", "networks count"];
            Some(words[usize::from(p.knows_where)].to_owned())
        }
        _ => None,
    }
}

/// What those whom a role is given to or taken from can do anyway: of the
/// actions in that role, by what is there with and without it.
fn stays(before: &State, after: &State, change: &Change, now: Time) -> Vec<Stay> {
    // Where the role is not there: before it is given, after it is taken.
    let grants = |s: &State| -> Vec<(String, Grant)> {
        let all = s.programs.iter();
        all.flat_map(|p| p.grants.iter().map(|g| (p.id.clone(), g.clone())))
            .collect()
    };
    let (without, about) = match change {
        Change::Give(give) => {
            let same = |(p, g): &(String, Grant)| {
                *p == give.program && g.holds(now) && (&g.role, &g.to) == (&give.role, &give.to)
            };
            (before, grants(after).into_iter().find(same))
        }
        Change::Take(id) => (after, grants(before).into_iter().find(|(_, g)| g.id == *id)),
        _ => return vec![],
    };
    let Some((program, grant)) = about else {
        return vec![];
    };
    let Ok(p) = without.program(&program) else {
        return vec![];
    };
    let actions = p.role_actions(&grant.role, now);
    let people = without.people.iter().filter(|p| p.open);
    let people = people.map(|p| Subject::Person(p.id));
    let programs = without.programs.iter();
    let programs = programs.map(|p| Subject::Program(p.id.clone()));
    let all = people.chain(programs);
    let mut found = vec![];
    for who in all.filter(|who| without.reaches(&grant.to, who)) {
        let roles = without.roles_of(p, &who, now);
        for action in &actions {
            let by = roles
                .iter()
                .find(|t| p.role_actions(&t.role, now).contains(action));
            found.extend(by.map(|by| Stay {
                program: program.clone(),
                who: who.clone(),
                action: action.clone(),
                by: by.clone(),
            }));
        }
    }
    found
}
