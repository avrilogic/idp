//! Everything that rights depend on, and what a change makes of it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use idp_rights::{Action, Rights, What};

use super::bundle::{WITH_KEYS, WITH_PROGRAMS};
use super::catalogue::Catalogue;
use super::grant::{Grant, Holder, OwnRole, RoleName, clean_until, clean_why};
use super::manifest::{Level, Manifest};
use super::rule::{Network, Rule, Sentence};
use crate::kernel::{Error, Kind, Result, Time, Uuid, refusal};

const MAX_OWN_ROLES: usize = 50;

/// The rights of one tenant, as they are at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Goes up with every change; a preview carries it.
    pub number: i64,
    /// Whoever has an account.
    pub people: Vec<Person>,
    /// Invitations that are out, each with the groups that come with it.
    pub invited: Vec<(Uuid, BTreeSet<Uuid>)>,
    pub groups: Vec<Group>,
    pub programs: Vec<Program>,
    pub rules: Vec<Rule>,
    pub networks: Vec<Network>,
    /// The keys of people. They never decide what somebody may do, so a change of
    /// theirs is no change of rights: it does not count the state up.
    pub keys: Vec<Key>,
}

/// Something that works in place of its owner, with less than they may.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub id: Uuid,
    pub owner: Uuid,
    pub name: String,
    /// An agent, no script.
    pub agent: bool,
    pub until: Option<Time>,
    /// Hashes, each with an end of its own if it has one.
    pub secrets: Vec<(Vec<u8>, Option<Time>)>,
    pub limits: Vec<KeyLimit>,
}

/// What a key was made for in one program.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyLimit {
    pub program: String,
    /// Everything up to this level.
    pub level: Option<Level>,
    /// Chosen by name.
    pub actions: BTreeSet<String>,
}

/// Whoever does something for themselves: a person, or a program. A key is neither,
/// it works in place of its owner.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    Person(Uuid),
    Program(String),
}

impl From<Uuid> for Subject {
    fn from(id: Uuid) -> Subject {
        Subject::Person(id)
    }
}

/// The key of a program on P-256, by which it proves itself to others: the two
/// numbers of the point, in base64url.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PublicKey {
    pub x: String,
    pub y: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    /// Whether the account is open. If not, they may do nothing.
    pub open: bool,
    /// Administers idp, and so can give roles.
    pub admin: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub members: BTreeSet<Uuid>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub access: Access,
    pub catalogue: Catalogue,
    /// Also those that are gone, for a while.
    pub own_roles: Vec<OwnRole>,
    /// Also those that have ended, for a while.
    pub grants: Vec<Grant>,
    /// An administrator has said that it knows where people are. Without that
    /// no network counts there (FR-319).
    pub knows_where: bool,
    /// What it has told, and when.
    pub heard: Option<Heard>,
    /// Those of its own; none if it connects with a password, or somebody else
    /// does it in its place. As with the keys of people, another one is no
    /// change of rights.
    pub proves_with: Vec<PublicKey>,
}

/// Who may use a program without having a role there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub everybody: bool,
    pub people: BTreeSet<Uuid>,
    pub groups: BTreeSet<Uuid>,
}

/// Which state of its rights a program has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    /// Which life of idp: higher after each restore.
    pub epoch: i64,
    pub version: i64,
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.epoch, self.version)
    }
}

/// What a program said when it last asked for its rights.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub at: Time,
    pub has: Option<At>,
    /// What there was for it then, and the hash of that.
    pub is: At,
    pub hash: Vec<u8>,
    /// Whether idp's rights count there, or are only compared.
    pub mode: Mode,
    /// Whether it says where people are when it asks what they may do.
    pub tells_where: bool,
    /// The newest format of a bundle that it understands.
    pub reads: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The program's own roles count; its log says where idp would differ.
    Compare,
    Idp,
}

/// A change of rights, whichever way it comes.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Give(Give),
    /// The grant with this id.
    Take(Uuid),
    SetOwnRole {
        program: String,
        /// None: a new one.
        id: Option<Uuid>,
        name: String,
        actions: BTreeSet<String>,
    },
    RemoveOwnRole(Uuid),
    /// Lets the manifest of this version count, which waits.
    Accept {
        program: String,
        version: i64,
    },
    /// Somebody is in these groups and in no others.
    Members {
        account: Uuid,
        groups: BTreeSet<Uuid>,
    },
    RemoveGroup(Uuid),
    /// Somebody new will be in these groups.
    Invite(BTreeSet<Uuid>),
    Access {
        program: String,
        access: Access,
    },
    SetRule {
        /// None: a new one.
        id: Option<Uuid>,
        is: Sentence,
    },
    RemoveRule(Uuid),
    SetNetwork {
        /// None: a new one.
        id: Option<Uuid>,
        name: String,
        ranges: Vec<idp_rights::Network>,
    },
    RemoveNetwork(Uuid),
    /// Whether a program knows where people are.
    KnowsWhere {
        program: String,
        yes: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Give {
    pub program: String,
    pub role: RoleName,
    pub to: Holder,
    pub until: Option<Time>,
    pub why: String,
}

/// Who changes something, when, and the id that something new gets.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stamp {
    pub by: Option<Uuid>,
    pub now: Time,
    pub id: Uuid,
}

/// Whoever will have an account tomorrow.
pub const NEWCOMER: Uuid = Uuid::nil();

pub(super) fn gone(what: &str) -> Error {
    refusal(
        Kind::NotFound,
        format!("this {what} is gone; load it again"),
    )
}

impl State {
    pub fn program(&self, id: &str) -> Result<&Program> {
        let found = self.programs.iter().find(|p| p.id == id);
        found.ok_or_else(|| gone("program"))
    }

    pub(super) fn program_mut(&mut self, id: &str) -> Result<&mut Program> {
        let found = self.programs.iter_mut().find(|p| p.id == id);
        found.ok_or_else(|| gone("program"))
    }

    pub fn person(&self, id: Uuid) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    pub fn group(&self, id: Uuid) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Whether something that is given to this holder is given to somebody. A
    /// program has only what was given to it by name: *everybody* means people.
    pub fn reaches(&self, to: &Holder, who: &Subject) -> bool {
        match (to, who) {
            (Holder::Person(id), Subject::Person(person)) => id == person,
            (Holder::Group(id), Subject::Person(person)) => {
                self.group(*id).is_some_and(|g| g.members.contains(person))
            }
            (Holder::Everybody, Subject::Person(_)) => true,
            (Holder::Program(id), Subject::Program(program)) => id == program,
            _ => false,
        }
    }

    /// By what somebody may use a program: without a role, or by one.
    pub fn let_in<'a>(
        &'a self,
        p: &'a Program,
        who: &'a Subject,
        now: Time,
    ) -> impl Iterator<Item = Holder> + 'a {
        let access = p.access.everybody.then_some(Holder::Everybody);
        let people = p.access.people.iter().map(|id| Holder::Person(*id));
        let groups = p.access.groups.iter().map(|id| Holder::Group(*id));
        let all = access.into_iter().chain(people).chain(groups);
        let grants = p.grants.iter().filter(move |g| g.holds(now)).map(|g| &g.to);
        all.filter(move |to| self.reaches(to, who))
            .chain(grants.filter(move |to| self.reaches(to, who)).cloned())
    }

    /// What people have in a program: the only place where groups become people.
    pub fn rights(&self, p: &Program, now: Time) -> Rights {
        let mut rights = Rights::default();
        for a in p.catalogue.actions(now) {
            let action = Action {
                person_only: a.person_only,
                proof: a.proof,
                ..Action::new(a.level)
            };
            rights.actions.insert(a.name.clone(), action);
        }
        rights.roles = p.catalogue.roles(now);
        for role in p.own_roles.iter().filter(|r| r.gone_at.is_none()) {
            let name = RoleName::Own(role.id).to_string();
            rights.roles.insert(name, role.actions.clone());
        }
        let roles = p.catalogue.accepted().map(|m| &m.roles);
        let everyone = roles.into_iter().flatten().filter(|r| r.everyone);
        rights.everyone = everyone.map(|r| r.name.clone()).collect();
        for person in self.people.iter().filter(|p| p.open) {
            let who = Subject::Person(person.id);
            if self.let_in(p, &who, now).next().is_some() {
                let grants = self.given(p, &who, now);
                rights.people.insert(person.id.to_string(), grants);
            }
        }
        rights.rules = self.rules_of(p);
        rights
    }

    /// The other programs that have a role in this one, and which.
    pub fn programs_in(&self, p: &Program, now: Time) -> BTreeMap<String, Vec<idp_rights::Grant>> {
        let grants = p.grants.iter().filter(|g| g.holds(now));
        let programs = grants.filter_map(|g| match &g.to {
            Holder::Program(id) => Some(id.clone()),
            _ => None,
        });
        let programs: BTreeSet<String> = programs.collect();
        let with = |id: String| {
            let who = Subject::Program(id.clone());
            (id, self.given(p, &who, now))
        };
        programs.into_iter().map(with).collect()
    }

    /// The roles that were given to somebody in a program, as it reads them.
    fn given(&self, p: &Program, who: &Subject, now: Time) -> Vec<idp_rights::Grant> {
        let theirs = |g: &&Grant| g.holds(now) && self.reaches(&g.to, who);
        let grants = p.grants.iter().filter(theirs);
        let grants = grants.map(|g| idp_rights::Grant {
            until: g.until.map(Time::unix_timestamp),
            ..idp_rights::Grant::new(g.id.to_string(), g.role.to_string())
        });
        let mut grants: Vec<_> = grants.collect();
        grants.sort_by(|a, b| a.id.cmp(&b.id));
        grants
    }

    /// How it is after a change.
    pub(super) fn after(&self, change: &Change, s: Stamp) -> Result<State> {
        let mut new = self.clone();
        match change {
            Change::Give(give) => {
                self.check_holder(&give.to)?;
                if let Holder::Program(id) = &give.to {
                    self.program(id)?.goes_into(self.program(&give.program)?)?;
                }
                new.program_mut(&give.program)?.give(give, s)?;
            }
            Change::Take(id) => {
                let mut all = new.programs.iter_mut().flat_map(|p| &mut p.grants);
                let grant = all.find(|g| g.id == *id && g.holds(s.now));
                grant.ok_or_else(|| gone("role"))?.take(s.by, s.now);
            }
            Change::SetOwnRole {
                program,
                id,
                name,
                actions,
            } => {
                let program = new.program_mut(program)?;
                program.set_own_role(*id, name, actions, s)?;
            }
            Change::RemoveOwnRole(id) => {
                let has = |p: &&mut Program| p.own_role(*id).is_some();
                let program = new.programs.iter_mut().find(has);
                program.ok_or_else(|| gone("role"))?.remove_own_role(*id, s);
            }
            Change::Accept { program, version } => {
                let waiting = self
                    .program(program)?
                    .catalogue
                    .waiting()
                    .map(|w| &w.manifest);
                let waiting = waiting.filter(|m| m.version == *version).cloned();
                let waiting = waiting.ok_or_else(|| {
                    let text = "this version does not wait any more; load it again";
                    refusal(Kind::Conflict, text)
                })?;
                new.accept(program, waiting, s.now)?;
            }
            Change::Members { account, groups } => new.set_groups(*account, groups)?,
            Change::RemoveGroup(id) => {
                new.group(*id).ok_or_else(|| gone("group"))?;
                new.groups.retain(|g| g.id != *id);
            }
            Change::Invite(groups) => new.set_groups(NEWCOMER, groups)?,
            Change::Access { program, access } => {
                new.program_mut(program)?.access = access.clone();
            }
            Change::SetRule { id, is } => new.set_rule(*id, is, s)?,
            Change::RemoveRule(id) => new.remove_rule(*id)?,
            Change::SetNetwork { id, name, ranges } => new.set_network(*id, name, ranges, s)?,
            Change::RemoveNetwork(id) => new.remove_network(*id)?,
            Change::KnowsWhere { program, yes } => {
                let program = new.program_mut(program)?;
                program.manifest()?;
                program.knows_where = *yes;
            }
        }
        Ok(new)
    }

    /// The same with everybody who could have rights tomorrow without anybody
    /// giving any: whoever is suspended, has an invitation, or opens an account.
    pub(super) fn widest(&self) -> State {
        let mut wide = self.clone();
        let invited = self.invited.iter().map(|(id, _)| *id);
        wide.people
            .extend(invited.chain([NEWCOMER]).map(|id| Person {
                id,
                name: String::new(),
                open: true,
                admin: false,
            }));
        wide.people.iter_mut().for_each(|p| p.open = true);
        for g in &mut wide.groups {
            let theirs = self.invited.iter().filter(|(_, all)| all.contains(&g.id));
            g.members.extend(theirs.map(|(id, _)| *id));
        }
        wide
    }

    /// Lets a manifest count. Own roles and rules take renamed actions along.
    pub(super) fn accept(&mut self, program: &str, new: Manifest, now: Time) -> Result<()> {
        let before = &self.program(program)?.catalogue;
        let renamed: Vec<_> = before.renamed(&new, now).cloned().collect();
        let take_along = |actions: &mut BTreeSet<String>| {
            for (old, name) in &renamed {
                if actions.contains(old) {
                    actions.insert(name.clone());
                }
            }
        };
        for rule in self.rules.iter_mut().filter(|r| r.is_about(program)) {
            if let What::Actions(actions) = &mut rule.is.what {
                take_along(actions);
            }
        }
        let p = self.program_mut(program)?;
        p.own_roles
            .iter_mut()
            .for_each(|r| take_along(&mut r.actions));
        p.catalogue.accept(new, now);
        Ok(())
    }

    pub(super) fn check_holder(&self, to: &Holder) -> Result<()> {
        match to {
            Holder::Person(id) if self.person(*id).is_none() => Err(gone("account")),
            Holder::Group(id) if self.group(*id).is_none() => Err(gone("group")),
            Holder::Program(id) => self.program(id).map(|_| ()),
            _ => Ok(()),
        }
    }

    fn set_groups(&mut self, account: Uuid, groups: &BTreeSet<Uuid>) -> Result<()> {
        if groups.iter().any(|id| self.group(*id).is_none()) {
            return Err(gone("group"));
        }
        for g in &mut self.groups {
            if groups.contains(&g.id) {
                g.members.insert(account);
            } else {
                g.members.remove(&account);
            }
        }
        Ok(())
    }
}

impl Key {
    pub fn holds(&self, now: Time) -> bool {
        self.until.is_none_or(|end| now < end)
    }

    /// The names of what it may do in a program at most. None: it was not made
    /// for it. What only a person does is never among them.
    pub fn actions(&self, p: &Program, now: Time) -> Option<BTreeSet<String>> {
        let limit = self.limits.iter().find(|l| l.program == p.id)?;
        // A limit has the new name only; an older image that still runs, or
        // comes back, asks with the old one.
        let renamed = p.catalogue.accepted().map_or(&[][..], |m| &m.renamed);
        let chosen = |name: &String| {
            let mut now = renamed.iter().filter(|(old, _)| old == name);
            limit.actions.contains(name) || now.any(|(_, new)| limit.actions.contains(new))
        };
        let covered = |a: &&super::Action| {
            let by_level = limit.level.is_some_and(|l| a.level <= l);
            !a.person_only && (by_level || chosen(&a.name))
        };
        let all = p.catalogue.actions(now).filter(covered);
        Some(all.map(|a| a.name.clone()).collect())
    }
}

impl Program {
    /// Whether keys work there: it says what can be done in it, and understands
    /// a bundle with keys.
    pub fn knows_keys(&self) -> bool {
        self.reads(WITH_KEYS) && self.catalogue.accepted().is_some()
    }

    /// Whether other programs can come in by a role of their own: it has said so
    /// by reading a bundle that names them.
    pub fn takes_programs(&self) -> bool {
        self.reads(WITH_PROGRAMS) && self.catalogue.accepted().is_some()
    }

    /// Whether it can prove itself to another program, and so have a role there.
    pub fn proves_itself(&self) -> bool {
        !self.proves_with.is_empty()
    }

    fn reads(&self, format: i64) -> bool {
        self.heard.as_ref().is_some_and(|h| h.reads >= format)
    }

    /// Whether this one can be given a role in the other at all.
    fn goes_into(&self, other: &Program) -> Result<()> {
        if self.id == other.id {
            let text = "a program has no role in itself";
            return Err(refusal(Kind::Invalid, text));
        }
        let name = &self.name;
        let text = match (self.proves_itself(), other.takes_programs()) {
            (true, true) => return Ok(()),
            (true, false) => format!("{} does not let other programs in yet", other.name),
            (false, _) => format!("{name} has no key of its own yet; connect it anew"),
        };
        Err(refusal(Kind::Precondition, text))
    }

    pub fn own_role(&self, id: Uuid) -> Option<&OwnRole> {
        let mut all = self.own_roles.iter();
        all.find(|r| r.id == id && r.gone_at.is_none())
    }

    /// What people call a role; None if there is none any more.
    pub fn role_title(&self, role: &RoleName) -> Option<&str> {
        match role {
            RoleName::Program(name) => {
                let role = self.catalogue.accepted()?.role(name)?;
                Some(&role.title)
            }
            RoleName::Own(id) => Some(&self.own_role(*id)?.name),
        }
    }

    /// What a role contains now.
    pub fn role_actions(&self, role: &RoleName, now: Time) -> BTreeSet<String> {
        match role {
            RoleName::Program(name) => {
                let mut all: BTreeMap<_, _> = self.catalogue.roles(now);
                all.remove(name).unwrap_or_default()
            }
            RoleName::Own(id) => {
                let role = self.own_role(*id);
                role.map(|r| r.actions.clone()).unwrap_or_default()
            }
        }
    }

    fn manifest(&self) -> Result<&Manifest> {
        self.catalogue.accepted().ok_or_else(|| {
            let text = "this program has not said yet what can be done in it";
            refusal(Kind::Precondition, text)
        })
    }

    /// Gives a role. Whoever has it already has it as said now.
    fn give(&mut self, give: &Give, s: Stamp) -> Result<()> {
        self.manifest()?;
        if self.role_title(&give.role).is_none() {
            return Err(gone("role"));
        }
        let grant = Grant {
            id: s.id,
            role: give.role.clone(),
            to: give.to.clone(),
            until: clean_until(give.until, s.now)?,
            why: clean_why(&give.why)?,
            given_by: s.by,
            given_at: s.now,
            taken_by: None,
            taken_at: None,
            used_at: None,
        };
        let same =
            |g: &&mut Grant| g.taken_at.is_none() && (&g.role, &g.to) == (&grant.role, &grant.to);
        for before in self.grants.iter_mut().filter(same) {
            before.take(s.by, s.now);
        }
        self.grants.push(grant);
        Ok(())
    }

    fn set_own_role(
        &mut self,
        id: Option<Uuid>,
        name: &str,
        actions: &BTreeSet<String>,
        s: Stamp,
    ) -> Result<()> {
        let manifest = self.manifest()?;
        let name = OwnRole::clean_name(name)?;
        let before = match id {
            Some(id) => Some(self.own_role(id).ok_or_else(|| gone("role"))?),
            None => None,
        };
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        let mut own = self.own_roles.iter().filter(|r| r.gone_at.is_none());
        let taken = manifest.roles.iter().any(|r| same(&r.title))
            || own.clone().any(|r| Some(r.id) != id && same(&r.name));
        if taken {
            let text = format!("there is already a role {name}");
            return Err(refusal(Kind::Exists, text));
        }
        if id.is_none() && own.by_ref().count() >= MAX_OWN_ROLES {
            let text = format!("at most {MAX_OWN_ROLES} roles of your own");
            return Err(refusal(Kind::Precondition, text));
        }
        if actions.is_empty() {
            let text = "choose at least one thing that can be done";
            return Err(refusal(Kind::Invalid, text));
        }
        let known = |a: &String| {
            manifest.action(a).is_some() || before.is_some_and(|r| r.actions.contains(a))
        };
        if let Some(a) = actions.iter().find(|a| !known(a)) {
            let text = format!("there is no action {a} any more; load the page again");
            return Err(refusal(Kind::Conflict, text));
        }
        let role = OwnRole {
            id: id.unwrap_or(s.id),
            name,
            actions: actions.clone(),
            made_with: manifest.version,
            gone_at: None,
        };
        self.own_roles.retain(|r| r.id != role.id);
        self.own_roles.push(role);
        Ok(())
    }

    fn remove_own_role(&mut self, id: Uuid, s: Stamp) {
        for role in self.own_roles.iter_mut().filter(|r| r.id == id) {
            role.gone_at = Some(s.now);
        }
        let of_it = |g: &&mut Grant| g.role == RoleName::Own(id) && g.taken_at.is_none();
        for grant in self.grants.iter_mut().filter(of_it) {
            grant.take(s.by, s.now);
        }
    }
}
