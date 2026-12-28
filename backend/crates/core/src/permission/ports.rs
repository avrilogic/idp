use super::{At, Bundle, Mode, Network, OwnRole, Program, Rule, State};
use crate::kernel::{Note, Result, TenantId, Time, Uuid, async_trait};

/// What a program says when it asks for its rights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    /// What it has already.
    pub has: Option<At>,
    pub mode: Mode,
    /// Whether it says where people are when it asks what they may do.
    pub tells_where: bool,
    /// The newest format of a bundle that it understands.
    pub reads: i64,
}

/// A bundle, and by what it is told apart from the one before.
pub struct Made {
    pub bundle: Bundle,
    pub hash: Vec<u8>,
}

/// Keeps catalogues, own roles, grants, rules, networks, and which state of its
/// rights each program has. Every method is one transaction.
///
/// A note that carries the number of a state is only written if that is still
/// the state; otherwise `Kind::Conflict`, and nothing has happened.
#[async_trait]
pub trait Store: Send + Sync {
    /// Everything that rights depend on. What has ended is there for a while.
    async fn state(&self, t: TenantId, now: Time) -> Result<State>;
    /// Saves what differs: catalogues, own roles, grants, rules and networks.
    /// Whoever has no way into a program any more is signed out there.
    async fn save(&self, t: TenantId, before: &State, after: &State, note: &Note) -> Result<()>;
    /// Makes the bundle of a program from the state of this moment, counts it
    /// up if it is another one than before, and keeps what the program told.
    /// None if `make` makes none.
    async fn bundle(
        &self,
        t: TenantId,
        program: &str,
        (told, now): (Told, Time),
        make: &(dyn for<'a> Fn(&'a State) -> Result<Option<Made>> + Sync),
    ) -> Result<Option<(At, Bundle)>>;
    /// Notes that programs did something in this one by a role of theirs. That is
    /// no change of rights.
    async fn used(&self, t: TenantId, program: &str, by: &[&str], now: Time) -> Result<()>;
    /// Signs out whoever was let in by a role that has ended by itself since.
    async fn end_what_is_over(&self, t: TenantId, since: Time, now: Time) -> Result<()>;
}

/// What differs between two lists of things that have an id: for stores.
#[derive(Debug, PartialEq)]
pub struct Changed<'a, T> {
    pub set: Vec<&'a T>,
    pub gone: Vec<Uuid>,
}

fn changed<'a, T: PartialEq>(old: &[T], new: &'a [T], id: fn(&T) -> Uuid) -> Changed<'a, T> {
    let there = |one: &T| new.iter().any(|n| id(n) == id(one));
    Changed {
        set: new.iter().filter(|n| !old.contains(n)).collect(),
        gone: old.iter().filter(|o| !there(o)).map(id).collect(),
    }
}

impl State {
    pub fn new_rules<'a>(&self, new: &'a State) -> Changed<'a, Rule> {
        changed(&self.rules, &new.rules, |r| r.id)
    }

    pub fn new_networks<'a>(&self, new: &'a State) -> Changed<'a, Network> {
        changed(&self.networks, &new.networks, |n| n.id)
    }

    /// The programs that are different, before and after.
    pub fn new_programs<'a>(
        &'a self,
        new: &'a State,
    ) -> impl Iterator<Item = (&'a Program, &'a Program)> {
        let all = self.programs.iter().zip(&new.programs);
        all.filter(|(old, new)| old != new)
    }
}

/// What differs between two states of a program: for stores.
#[derive(Debug, PartialEq)]
pub struct Difference<'a> {
    pub catalogue: bool,
    /// The actions that have another name from now on, old and new: what keys
    /// were made for goes along.
    pub renamed: Vec<&'a (String, String)>,
    pub knows_where: bool,
    pub own_roles: Vec<&'a OwnRole>,
    pub grants: Vec<&'a super::Grant>,
}

impl Program {
    pub fn differs<'a>(&self, new: &'a Program, now: Time) -> Difference<'a> {
        let counts = new.catalogue.accepted();
        let counts = counts.filter(|m| self.catalogue.accepted() != Some(m));
        let own = |r: &&OwnRole| !self.own_roles.contains(r);
        let grants = |g: &&super::Grant| !self.grants.contains(g);
        Difference {
            catalogue: self.catalogue != new.catalogue,
            renamed: counts
                .into_iter()
                .flat_map(|m| self.catalogue.renamed(m, now))
                .collect(),
            knows_where: self.knows_where != new.knows_where,
            own_roles: new.own_roles.iter().filter(own).collect(),
            grants: new.grants.iter().filter(grants).collect(),
        }
    }
}
