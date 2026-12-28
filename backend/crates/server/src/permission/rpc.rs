//! Serves RightsService, and weighs every call that changes who may do what,
//! also those of other services: here is the one place that reads them all.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use buffa_types::google::protobuf::Timestamp;
use connectrpc::{ConnectError, Payload, RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::kernel::{Kind, TenantId, Time, Uuid, refusal};
use idp_core::permission::{
    Access, Action, Can, Catalogue, Change, Circumstances, Effect, Fact, Factor, Give, Grant,
    Heard, Holder, InProgram, Level, Manifest, Met, Mode, NEWCOMER, Needed, Network, Preview,
    Program, Proof, Results, RoleName, Rule, Safeguard, Sentence, Service, State, Subject, Through,
    Unless, What, Whom,
};

use crate::rpcx::{self, admin, id, ids, time, to_connect};

pub struct Handler(pub Arc<Service>);

type Answer<T> = std::result::Result<T, ConnectError>;

fn invalid(text: &str) -> ConnectError {
    to_connect(refusal(Kind::Invalid, text))
}

/// What a call would change; None: nothing about rights.
struct Call {
    change: Option<Change>,
    seen: i64,
}

fn call(change: Change, seen: i64) -> Call {
    let change = Some(change);
    Call { change, seen }
}

fn group_ids(all: &[String]) -> Answer<BTreeSet<Uuid>> {
    Ok(ids(all.iter().map(String::as_str))?.into_iter().collect())
}

fn read_role(text: &str) -> Answer<RoleName> {
    Ok(match text.strip_prefix("own:") {
        Some(own) => RoleName::Own(id(own)?),
        None => RoleName::Program(text.to_owned()),
    })
}

fn read_own_role(text: &str) -> Answer<Uuid> {
    match read_role(text)? {
        RoleName::Own(id) => Ok(id),
        RoleName::Program(_) => Err(invalid("this role belongs to the program")),
    }
}

fn read_holder(h: &pb::Holder) -> Answer<Holder> {
    Ok(match &h.who {
        Some(pb::holder::Who::AccountId(a)) => Holder::Person(id(a)?),
        Some(pb::holder::Who::GroupId(g)) => Holder::Group(id(g)?),
        Some(pb::holder::Who::Everybody(true)) => Holder::Everybody,
        Some(pb::holder::Who::ProgramId(p)) => Holder::Program(p.clone()),
        _ => return Err(invalid("say who gets the role")),
    })
}

fn read_time(t: &Timestamp) -> Answer<Time> {
    Time::from_unix_timestamp(t.seconds).map_err(|_| invalid("this is no time"))
}

impl TryFrom<&pb::GiveRoleRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::GiveRoleRequest) -> Answer<Call> {
        let give = Give {
            program: r.program_id.clone(),
            role: read_role(&r.role)?,
            to: read_holder(&r.holder)?,
            until: r.until.as_option().map(read_time).transpose()?,
            why: r.why.clone(),
        };
        Ok(call(Change::Give(give), r.seen))
    }
}

impl TryFrom<&pb::TakeRoleRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::TakeRoleRequest) -> Answer<Call> {
        Ok(call(Change::Take(id(&r.grant_id)?), r.seen))
    }
}

impl TryFrom<&pb::SetOwnRoleRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::SetOwnRoleRequest) -> Answer<Call> {
        let role = Some(&r.role).filter(|role| !role.is_empty());
        let change = Change::SetOwnRole {
            program: r.program_id.clone(),
            id: role.map(|role| read_own_role(role)).transpose()?,
            name: r.name.clone(),
            actions: r.actions.iter().cloned().collect(),
        };
        Ok(call(change, r.seen))
    }
}

impl TryFrom<&pb::RemoveOwnRoleRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::RemoveOwnRoleRequest) -> Answer<Call> {
        Ok(call(Change::RemoveOwnRole(read_own_role(&r.role)?), r.seen))
    }
}

impl TryFrom<&pb::DecideManifestRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::DecideManifestRequest) -> Answer<Call> {
        let accept = Change::Accept {
            program: r.program_id.clone(),
            version: r.version,
        };
        Ok(Call {
            change: r.accept.then_some(accept),
            seen: r.seen,
        })
    }
}

impl TryFrom<&pb::SetGroupsRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::SetGroupsRequest) -> Answer<Call> {
        let change = Change::Members {
            account: id(&r.id)?,
            groups: group_ids(&r.group_ids)?,
        };
        Ok(call(change, r.seen))
    }
}

impl TryFrom<&pb::RemoveGroupRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::RemoveGroupRequest) -> Answer<Call> {
        Ok(call(Change::RemoveGroup(id(&r.id)?), r.seen))
    }
}

impl TryFrom<&pb::InviteRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::InviteRequest) -> Answer<Call> {
        Ok(call(Change::Invite(group_ids(&r.group_ids)?), r.seen))
    }
}

impl TryFrom<&pb::SetAccessRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::SetAccessRequest) -> Answer<Call> {
        let change = Change::Access {
            program: r.id.clone(),
            access: Access {
                everybody: r.access.everybody,
                people: group_ids(&r.access.people_ids)?,
                groups: group_ids(&r.access.group_ids)?,
            },
        };
        Ok(call(change, r.seen))
    }
}

fn read_unless(r: &pb::Rule) -> Answer<Unless> {
    Ok(Unless {
        networks: group_ids(&r.network_ids)?,
        with: match r.with.as_known() {
            Some(pb::Needed::NEEDED_UNSPECIFIED) => None,
            Some(pb::Needed::NEEDED_SECOND_FACTOR) => Some(Factor::SecondFactor),
            Some(pb::Needed::NEEDED_PASSKEY) => Some(Factor::Passkey),
            _ => return Err(invalid("choose a second factor or a passkey")),
        },
        lately: r.lately,
    })
}

impl TryFrom<&pb::SetRuleRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::SetRuleRequest) -> Answer<Call> {
        let (rule, seen) = (&r.rule, r.seen);
        let actions = || rule.actions.iter().cloned().collect();
        let is = Sentence {
            name: rule.name.clone(),
            who: match rule.who.as_known() {
                Some(pb::rule::Who::WHO_EVERYBODY) => Whom::Everybody,
                Some(pb::rule::Who::WHO_THESE) => {
                    Whom::These(rule.these.iter().map(read_holder).collect::<Answer<_>>()?)
                }
                Some(pb::rule::Who::WHO_KEYS) => Whom::Keys,
                _ => return Err(invalid("say whom the rule concerns")),
            },
            what: match rule.level.as_known() {
                Some(pb::Level::LEVEL_READ) => What::Everything,
                Some(pb::Level::LEVEL_CHANGE) => What::From(Level::Change),
                Some(pb::Level::LEVEL_MANAGE) => What::From(Level::Manage),
                Some(pb::Level::LEVEL_UNSPECIFIED) => What::Actions(actions()),
                None => return Err(invalid("say what the rule concerns")),
            },
            programs: (!rule.all_programs).then(|| rule.program_ids.iter().cloned().collect()),
            unless: read_unless(rule)?,
        };
        let id = new_or(&rule.id)?;
        Ok(call(Change::SetRule { id, is }, seen))
    }
}

/// None: a new one.
fn new_or(text: &str) -> Answer<Option<Uuid>> {
    (!text.is_empty()).then(|| id(text)).transpose()
}

impl TryFrom<&pb::RemoveRuleRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::RemoveRuleRequest) -> Answer<Call> {
        Ok(call(Change::RemoveRule(id(&r.id)?), r.seen))
    }
}

impl TryFrom<&pb::SetNetworkRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::SetNetworkRequest) -> Answer<Call> {
        let ranges = r.network.ranges.iter().map(|r| Network::read_range(r));
        let change = Change::SetNetwork {
            id: new_or(&r.network.id)?,
            name: r.network.name.clone(),
            ranges: ranges
                .collect::<std::result::Result<_, _>>()
                .map_err(to_connect)?,
        };
        Ok(call(change, r.seen))
    }
}

impl TryFrom<&pb::RemoveNetworkRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::RemoveNetworkRequest) -> Answer<Call> {
        Ok(call(Change::RemoveNetwork(id(&r.id)?), r.seen))
    }
}

impl TryFrom<&pb::SetKnowsWhereRequest> for Call {
    type Error = ConnectError;

    fn try_from(r: &pb::SetKnowsWhereRequest) -> Answer<Call> {
        let change = Change::KnowsWhere {
            program: r.program_id.clone(),
            yes: r.yes,
        };
        Ok(call(change, r.seen))
    }
}

/// Reads a call out of what came in. The names are those of `access.rs`.
fn read(path: &str, body: &Payload) -> Answer<Call> {
    match path {
        "/idp.v1.RightsService/GiveRole" => body.message::<pb::GiveRoleRequest>()?.try_into(),
        "/idp.v1.RightsService/TakeRole" => body.message::<pb::TakeRoleRequest>()?.try_into(),
        "/idp.v1.RightsService/SetOwnRole" => body.message::<pb::SetOwnRoleRequest>()?.try_into(),
        "/idp.v1.RightsService/RemoveOwnRole" => {
            body.message::<pb::RemoveOwnRoleRequest>()?.try_into()
        }
        "/idp.v1.RightsService/DecideManifest" => {
            body.message::<pb::DecideManifestRequest>()?.try_into()
        }
        "/idp.v1.RightsService/SetRule" => body.message::<pb::SetRuleRequest>()?.try_into(),
        "/idp.v1.RightsService/RemoveRule" => body.message::<pb::RemoveRuleRequest>()?.try_into(),
        "/idp.v1.RightsService/SetNetwork" => body.message::<pb::SetNetworkRequest>()?.try_into(),
        "/idp.v1.RightsService/RemoveNetwork" => {
            body.message::<pb::RemoveNetworkRequest>()?.try_into()
        }
        "/idp.v1.RightsService/SetKnowsWhere" => {
            body.message::<pb::SetKnowsWhereRequest>()?.try_into()
        }
        "/idp.v1.PeopleService/SetGroups" => body.message::<pb::SetGroupsRequest>()?.try_into(),
        "/idp.v1.PeopleService/RemoveGroup" => body.message::<pb::RemoveGroupRequest>()?.try_into(),
        "/idp.v1.PeopleService/Invite" => body.message::<pb::InviteRequest>()?.try_into(),
        "/idp.v1.ProgramService/SetAccess" => body.message::<pb::SetAccessRequest>()?.try_into(),
        _ => {
            tracing::error!(path, "a call that nobody can weigh");
            Err(ConnectError::internal("internal error"))
        }
    }
}

#[connectrpc::async_trait]
impl rpcx::Weigher for Handler {
    async fn weigh(&self, t: TenantId, path: &str, body: &Payload) -> Answer<rpcx::Weighed> {
        let Call { change, seen } = read(path, body)?;
        let state = self.0.state(t).await.map_err(to_connect)?;
        let number = state.number;
        if seen != 0 && seen != number {
            return Err(to_connect(refusal(
                Kind::Conflict,
                "rights were changed in the meantime; look at it again",
            )));
        }
        let confirm = match change {
            Some(change) => {
                let preview = self.0.preview(state, &change).map_err(to_connect)?;
                preview.effect.manages()
            }
            None => false,
        };
        Ok(rpcx::Weighed {
            seen: number,
            confirm,
            read: seen != 0,
        })
    }
}

fn level(l: Level) -> pb::Level {
    match l {
        Level::Read => pb::Level::LEVEL_READ,
        Level::Change => pb::Level::LEVEL_CHANGE,
        Level::Manage => pb::Level::LEVEL_MANAGE,
    }
}

fn needed(n: Needed) -> pb::Needed {
    match n {
        Needed::Again => pb::Needed::NEEDED_AGAIN,
        Needed::SecondFactor => pb::Needed::NEEDED_SECOND_FACTOR,
        Needed::Passkey => pb::Needed::NEEDED_PASSKEY,
    }
}

fn proof(p: Proof) -> pb::Needed {
    match p {
        Proof::Again => pb::Needed::NEEDED_AGAIN,
        Proof::SecondFactor => pb::Needed::NEEDED_SECOND_FACTOR,
    }
}

/// What a rule asks for.
fn factor(f: Factor) -> pb::Needed {
    match f {
        Factor::Password => pb::Needed::NEEDED_UNSPECIFIED,
        Factor::SecondFactor => pb::Needed::NEEDED_SECOND_FACTOR,
        Factor::Passkey => pb::Needed::NEEDED_PASSKEY,
    }
}

fn action(c: &Catalogue, a: &Action, gone: bool) -> pb::Action {
    pb::Action {
        proof: a.proof.map(proof).unwrap_or_default().into(),
        came_with: c.came(&a.name).unwrap_or_default(),
        name: a.name.clone(),
        title: a.title.clone(),
        help: a.help.clone().unwrap_or_default(),
        level: level(a.level).into(),
        person_only: a.person_only,
        gone,
        ..Default::default()
    }
}

/// An action of a program by its name, also one that is gone.
fn named(p: &Program, name: &str, now: Time) -> Option<pb::Action> {
    let gone = p
        .catalogue
        .accepted()
        .is_none_or(|m| m.action(name).is_none());
    p.catalogue
        .action(name, now)
        .map(|a| action(&p.catalogue, a, gone))
}

fn holder(h: &Holder) -> pb::Holder {
    pb::Holder {
        who: Some(match h {
            Holder::Person(id) => pb::holder::Who::AccountId(id.to_string()),
            Holder::Group(id) => pb::holder::Who::GroupId(id.to_string()),
            Holder::Everybody => pb::holder::Who::Everybody(true),
            Holder::Program(id) => pb::holder::Who::ProgramId(id.clone()),
        }),
        ..Default::default()
    }
}

fn some_id(id: Option<Uuid>) -> String {
    id.map(|id| id.to_string()).unwrap_or_default()
}

fn some_ids(all: impl IntoIterator<Item = Uuid>) -> Vec<String> {
    all.into_iter().map(|id| id.to_string()).collect()
}

fn grant(g: &Grant) -> pb::Grant {
    pb::Grant {
        id: g.id.to_string(),
        role: g.role.to_string(),
        holder: holder(&g.to).into(),
        until: g.until.map(time).into(),
        why: g.why.clone(),
        given_by: some_id(g.given_by),
        given_at: time(g.given_at).into(),
        used_at: g.used_at.map(time).into(),
        ..Default::default()
    }
}

fn through(p: &Program, t: &Through) -> pb::Through {
    pb::Through {
        role: t.role.to_string(),
        title: p.role_title(&t.role).unwrap_or_default().to_owned(),
        holder: t.to.as_ref().map(holder).into(),
        until: t.until.map(time).into(),
        why: t.why.clone(),
        used_at: t.used_at.map(time).into(),
        ..Default::default()
    }
}

/// The program's roles in its order, then the administrators' own.
fn roles(p: &Program, now: Time) -> Vec<pb::Role> {
    let actions = |role: &RoleName| p.role_actions(role, now).into_iter().collect();
    let manifest = p.catalogue.accepted().into_iter();
    let its = manifest.flat_map(|m| &m.roles).map(|r| pb::Role {
        id: r.name.clone(),
        title: r.title.clone(),
        help: r.help.clone().unwrap_or_default(),
        actions: actions(&RoleName::Program(r.name.clone())),
        everyone: r.everyone,
        ..Default::default()
    });
    let own = p.own_roles.iter().filter(|r| r.gone_at.is_none());
    let own = own.map(|r| pb::Role {
        id: RoleName::Own(r.id).to_string(),
        title: r.name.clone(),
        actions: actions(&RoleName::Own(r.id)),
        own: true,
        made_with: r.made_with,
        ..Default::default()
    });
    its.chain(own).collect()
}

fn somebody(state: &State, who: &Subject) -> pb::Somebody {
    let id = match who {
        Subject::Person(id) => *id,
        Subject::Program(id) => {
            let name = state.program(id).map(|p| p.name.clone());
            return pb::Somebody {
                kind: pb::somebody::Kind::KIND_PROGRAM.into(),
                id: id.clone(),
                name: name.unwrap_or_default(),
                ..Default::default()
            };
        }
    };
    let person = state.person(id);
    let kind = match person {
        Some(p) if p.open => pb::somebody::Kind::KIND_PERSON,
        Some(_) => pb::somebody::Kind::KIND_SUSPENDED,
        None if id == NEWCOMER => pb::somebody::Kind::KIND_NEWCOMER,
        None => pb::somebody::Kind::KIND_INVITED,
    };
    pb::Somebody {
        kind: kind.into(),
        id: some_id(person.map(|p| p.id)),
        name: person.map(|p| p.name.clone()).unwrap_or_default(),
        ..Default::default()
    }
}

/// An effect in the words of the contract, with the names out of both states.
struct Told<'a> {
    before: &'a State,
    after: &'a State,
    now: Time,
}

impl Told<'_> {
    fn action(&self, program: &str, name: &str) -> pb::Action {
        let in_state = |s: &State| {
            let p = s.program(program).ok()?;
            named(p, name, self.now)
        };
        let found = in_state(self.after).or_else(|| in_state(self.before));
        found.unwrap_or_else(|| pb::Action {
            name: name.to_owned(),
            title: name.to_owned(),
            ..Default::default()
        })
    }

    fn shifts(&self, p: &InProgram, all: &[Can]) -> Vec<pb::Shift> {
        let mut by_action: BTreeMap<&str, Vec<pb::Somebody>> = BTreeMap::new();
        for (who, action) in all {
            let who = somebody(self.before, who);
            by_action.entry(action).or_default().push(who);
        }
        let shift = |(name, people)| pb::Shift {
            action: self.action(&p.program, name).into(),
            people,
            ..Default::default()
        };
        by_action.into_iter().map(shift).collect()
    }

    fn program_name(&self, program: &str) -> String {
        let program = self.after.program(program);
        program.map(|p| p.name.clone()).unwrap_or_default()
    }

    fn in_program(&self, p: &InProgram) -> pb::ProgramEffect {
        let people = |all: &[Uuid]| {
            let all = all.iter().map(|id| Subject::Person(*id));
            all.map(|who| somebody(self.before, &who)).collect()
        };
        let weaker = |what: Safeguard| {
            let all = p.weaker.iter().filter(|w| w.what == what);
            let all = all.map(|w| pb::Shift {
                action: self.action(&p.program, &w.action).into(),
                people: w.who.iter().map(|w| somebody(self.before, w)).collect(),
                ..Default::default()
            });
            all.collect()
        };
        pb::ProgramEffect {
            program_id: p.program.clone(),
            program_name: self.program_name(&p.program),
            let_in: people(&p.let_in),
            shut_out: people(&p.shut_out),
            gains: self.shifts(p, &p.gains),
            loses: self.shifts(p, &p.loses),
            longer: self.shifts(p, &p.longer),
            shorter: self.shifts(p, &p.shorter),
            freer: self.shifts(p, &p.freer),
            stricter: self.shifts(p, &p.stricter),
            no_longer_manage: weaker(Safeguard::Level),
            no_longer_in_person: weaker(Safeguard::PersonOnly),
            manages: p.manages,
            nobody_manages: p.nobody_manages,
            ..Default::default()
        }
    }

    fn effect(&self, e: &Effect) -> pb::Effect {
        pb::Effect {
            programs: e.programs.iter().map(|p| self.in_program(p)).collect(),
            ..Default::default()
        }
    }
}

fn told(p: &Preview, now: Time) -> Told<'_> {
    Told {
        before: &p.before,
        after: &p.after,
        now,
    }
}

/// Where the administrator is, and how they signed in.
fn stands(ctx: &RequestContext, now: Time) -> Answer<Circumstances> {
    let s: Option<&rpcx::Stands> = ctx.extensions().get();
    let s = s.ok_or_else(|| ConnectError::internal("internal error"))?;
    Ok(Circumstances {
        from: s.at,
        signed_in: Some((now - s.signed_in_at).whole_seconds()),
        with: Some(match s.strength {
            "phr" => Factor::Passkey,
            "2" => Factor::SecondFactor,
            _ => Factor::Password,
        }),
        ..Circumstances::default()
    })
}

fn condition(c: Met, met: bool) -> pb::Condition {
    use pb::condition::Is;
    pb::Condition {
        is: Some(match c {
            Met::Network(id) => Is::NetworkId(id.to_string()),
            Met::With(f) => Is::With(factor(f).into()),
            Met::Lately => Is::Lately(true),
        }),
        met,
        ..Default::default()
    }
}

fn rule(r: &Rule) -> pb::Rule {
    use pb::rule::Who;
    let these = match &r.is.who {
        Whom::These(all) => all.iter().map(holder).collect(),
        _ => vec![],
    };
    let (from, actions) = match &r.is.what {
        What::Everything => (pb::Level::LEVEL_READ, vec![]),
        What::From(l) => (level(*l), vec![]),
        What::Actions(all) => (pb::Level::LEVEL_UNSPECIFIED, all.iter().cloned().collect()),
    };
    let unless = &r.is.unless;
    pb::Rule {
        id: r.id.to_string(),
        name: r.is.name.clone(),
        who: match &r.is.who {
            Whom::Everybody => Who::WHO_EVERYBODY,
            Whom::These(_) => Who::WHO_THESE,
            Whom::Keys => Who::WHO_KEYS,
        }
        .into(),
        these,
        level: from.into(),
        actions,
        all_programs: r.is.programs.is_none(),
        program_ids: r.is.programs.iter().flatten().cloned().collect(),
        network_ids: unless.networks.iter().map(Uuid::to_string).collect(),
        with: unless.with.map(factor).unwrap_or_default().into(),
        lately: unless.lately,
        ..Default::default()
    }
}

fn network(n: &Network) -> pb::Network {
    pb::Network {
        id: n.id.to_string(),
        name: n.name.clone(),
        ranges: n.ranges.iter().map(ToString::to_string).collect(),
        ..Default::default()
    }
}

impl Handler {
    async fn state(&self, t: TenantId) -> Answer<State> {
        self.0.state(t).await.map_err(to_connect)
    }

    fn program(&self, state: &State, p: &Program) -> Answer<pb::ProgramRights> {
        let now = (self.0.now)();
        let accepted = p.catalogue.accepted();
        let waiting = match p.catalogue.waiting() {
            Some(w) => {
                let accept = Change::Accept {
                    program: p.id.clone(),
                    version: w.manifest.version,
                };
                let preview = self.0.preview(state.clone(), &accept);
                let preview = preview.map_err(to_connect)?;
                let new = &w.manifest;
                let moved = |name: &str| new.renamed.iter().any(|(a, b)| a == name || b == name);
                let missing = |all: &[Action], from: Option<&Manifest>| -> Vec<pb::Action> {
                    let gone = |a: &&Action| {
                        let there = from.is_some_and(|m| m.action(&a.name).is_some());
                        !there && !moved(&a.name)
                    };
                    let gone = all.iter().filter(gone);
                    gone.map(|a| action(&p.catalogue, a, false)).collect()
                };
                Some(pb::Waiting {
                    adds: missing(&new.actions, accepted),
                    drops: missing(accepted.map_or(&[], |m| m.actions.as_slice()), Some(new)),
                    version: w.manifest.version,
                    since: time(w.since).into(),
                    put_off: w.put_off,
                    effect: told(&preview, now).effect(&preview.effect).into(),
                    ..Default::default()
                })
            }
            None => None,
        };
        let failed = p.catalogue.failed().map(|f| pb::Failed {
            at: time(f.at).into(),
            mistakes: f
                .mistakes
                .iter()
                .map(|m| pb::Mistake {
                    at: m.at.clone(),
                    says: m.says.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        let heard = p.heard.as_ref().map(|h: &Heard| pb::Heard {
            at: time(h.at).into(),
            arrived: self.0.arrived(state, p),
            compares: h.mode == Mode::Compare,
            tells_where: h.tells_where,
            ..Default::default()
        });
        let actions = accepted.into_iter().flat_map(|m| &m.actions);
        let actions = actions.map(|a| action(&p.catalogue, a, false));
        let gone = p.catalogue.retired(now);
        let gone = gone.map(|r| action(&p.catalogue, &r.action, true));
        Ok(pb::ProgramRights {
            program_id: p.id.clone(),
            version: accepted.map_or(0, |m| m.version),
            title: accepted.map(|m| m.title.clone()).unwrap_or_default(),
            actions: actions.chain(gone).collect(),
            roles: roles(p, now),
            grants: p
                .grants
                .iter()
                .filter(|g| g.holds(now))
                .map(grant)
                .collect(),
            waiting: waiting.into(),
            failed: failed.into(),
            heard: heard.into(),
            knows_where: p.knows_where,
            takes_programs: p.takes_programs(),
            proves_itself: p.proves_itself(),
            ..Default::default()
        })
    }

    /// Makes a change that the guard has weighed.
    async fn change(&self, ctx: &RequestContext, call: Answer<Call>) -> Answer<()> {
        let by = admin(ctx)?;
        let Some(change) = call?.change else {
            return Err(invalid("there is nothing to change"));
        };
        let done = self.0.change(by.tenant, &by.origin(), &change).await;
        done.map_err(to_connect)
    }
}

impl pb::RightsService for Handler {
    async fn list_rights(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ListRightsRequest>,
    ) -> ServiceResult<pb::ListRightsResponse> {
        let state = self.state(admin(&ctx)?.tenant).await?;
        let programs = match r.program_id {
            "" => state.programs.iter().collect(),
            id => vec![state.program(id).map_err(to_connect)?],
        };
        let programs = programs.into_iter().map(|p| self.program(&state, p));
        Response::ok(pb::ListRightsResponse {
            programs: programs.collect::<Answer<_>>()?,
            ..Default::default()
        })
    }

    async fn get_holder_rights(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GetHolderRightsRequest>,
    ) -> ServiceResult<pb::GetHolderRightsResponse> {
        let state = self.state(admin(&ctx)?.tenant).await?;
        let now = (self.0.now)();
        let found = match r.to_owned_message().who {
            Some(pb::get_holder_rights_request::Who::AccountId(a)) => {
                state.results(&Subject::Person(id(&a)?), now)
            }
            Some(pb::get_holder_rights_request::Who::GroupId(g)) => {
                state.results_of_group(id(&g)?, now)
            }
            Some(pb::get_holder_rights_request::Who::ProgramId(p)) => {
                state.results(&Subject::Program(p), now)
            }
            None => return Err(invalid("say who")),
        };
        let one = |r: &Results| -> Option<pb::HolderRights> {
            let p = state.program(&r.program).ok()?;
            Some(pb::HolderRights {
                program_id: p.id.clone(),
                program_name: p.name.clone(),
                let_in: r.let_in.iter().map(holder).collect(),
                roles: r.roles.iter().map(|t| through(p, t)).collect(),
                actions: r.actions.iter().filter_map(|a| named(p, a, now)).collect(),
                limits: r
                    .limits
                    .iter()
                    .map(|l| pb::Limit {
                        rule_id: l.rule.to_string(),
                        actions: l.actions.iter().filter_map(|a| named(p, a, now)).collect(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        };
        Response::ok(pb::GetHolderRightsResponse {
            programs: found.iter().filter_map(one).collect(),
            ..Default::default()
        })
    }

    async fn weigh(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::WeighRequest>,
    ) -> ServiceResult<pb::WeighResponse> {
        use pb::weigh_request::Change as One;
        let r = r.to_owned_message();
        let call: Call = match r.change.as_ref().ok_or_else(|| invalid("say what"))? {
            One::GiveRole(r) => (&**r).try_into(),
            One::TakeRole(r) => (&**r).try_into(),
            One::SetOwnRole(r) => (&**r).try_into(),
            One::RemoveOwnRole(r) => (&**r).try_into(),
            One::DecideManifest(r) => (&**r).try_into(),
            One::SetGroups(r) => (&**r).try_into(),
            One::RemoveGroup(r) => (&**r).try_into(),
            One::Invite(r) => (&**r).try_into(),
            One::SetAccess(r) => (&**r).try_into(),
            One::SetRule(r) => (&**r).try_into(),
            One::RemoveRule(r) => (&**r).try_into(),
            One::SetNetwork(r) => (&**r).try_into(),
            One::RemoveNetwork(r) => (&**r).try_into(),
            One::SetKnowsWhere(r) => (&**r).try_into(),
        }?;
        let change = call.change.ok_or_else(|| invalid("this changes nothing"))?;
        let me = admin(&ctx)?;
        let preview = self.0.weigh(me.tenant, &change).await;
        let preview = preview.map_err(to_connect)?;
        let now = (self.0.now)();
        let told = told(&preview, now);
        let here = self.0.from_here(&preview, me.id, &stands(&ctx, now)?);
        let from_here = here.iter().map(|h| pb::FromHere {
            program_id: h.program.clone(),
            program_name: told.program_name(&h.program),
            actions: h
                .actions
                .iter()
                .map(|a| told.action(&h.program, a))
                .collect(),
            needs: h.needs.map(needed).unwrap_or_default().into(),
            ..Default::default()
        });
        let stays = preview.stays.iter().filter_map(|s| {
            let p = preview.before.program(&s.program).ok()?;
            Some(pb::Stay {
                who: somebody(&preview.before, &s.who).into(),
                action: told.action(&s.program, &s.action).into(),
                by: through(p, &s.by).into(),
                ..Default::default()
            })
        });
        Response::ok(pb::WeighResponse {
            seen: preview.before.number,
            effect: told.effect(&preview.effect).into(),
            confirm: preview.effect.manages(),
            stays: stays.collect(),
            from_here: from_here.collect(),
            ..Default::default()
        })
    }

    async fn give_role(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GiveRoleRequest>,
    ) -> ServiceResult<pb::GiveRoleResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::GiveRoleResponse::default())
    }

    async fn take_role(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::TakeRoleRequest>,
    ) -> ServiceResult<pb::TakeRoleResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::TakeRoleResponse::default())
    }

    async fn set_own_role(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetOwnRoleRequest>,
    ) -> ServiceResult<pb::SetOwnRoleResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::SetOwnRoleResponse::default())
    }

    async fn remove_own_role(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveOwnRoleRequest>,
    ) -> ServiceResult<pb::RemoveOwnRoleResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::RemoveOwnRoleResponse::default())
    }

    async fn decide_manifest(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::DecideManifestRequest>,
    ) -> ServiceResult<pb::DecideManifestResponse> {
        if r.accept {
            self.change(&ctx, (&r.to_owned_message()).try_into())
                .await?;
        } else {
            let by = admin(&ctx)?;
            let done = self.0.put_off(by.tenant, &by.origin(), r.program_id).await;
            done.map_err(to_connect)?;
        }
        Response::ok(pb::DecideManifestResponse::default())
    }

    async fn why_not(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::WhyNotRequest>,
    ) -> ServiceResult<pb::WhyNotResponse> {
        let state = self.state(admin(&ctx)?.tenant).await?;
        let now = (self.0.now)();
        let who = match r.asking_program_id {
            "" => Subject::Person(id(r.account_id)?),
            // The page would else explain a program that is gone.
            asks => Subject::Program(state.program(asks).map_err(to_connect)?.id.clone()),
        };
        let p = state.program(r.program_id).map_err(to_connect)?;
        let network = new_or(r.network_id)?.and_then(|id| state.network(id));
        let c = Circumstances {
            signed_in: r.lately.then_some(0),
            with: Some(match r.with.as_known() {
                Some(pb::Needed::NEEDED_PASSKEY) => Factor::Passkey,
                Some(pb::Needed::NEEDED_SECOND_FACTOR) => Factor::SecondFactor,
                _ => Factor::Password,
            }),
            ..Circumstances::default()
        };
        let c = network.map_or(c, |n| n.around(c));
        let why = state.why((r.program_id, &who, r.action), (r.by_key, &c), now);
        let why = why.map_err(to_connect)?;
        use pb::fact::Step;
        let fact = |f: &Fact| {
            let one = |step: Step, ok: bool| pb::Fact {
                step: step.into(),
                ok,
                ..Default::default()
            };
            match f {
                Fact::Fresh(ok, at) => pb::Fact {
                    heard: at.map(time).into(),
                    ..one(Step::STEP_FRESH, *ok)
                },
                Fact::Known(ok) => one(Step::STEP_KNOWN, *ok),
                Fact::LetIn(all) => pb::Fact {
                    let_in: all.iter().map(holder).collect(),
                    ..one(Step::STEP_LET_IN, !all.is_empty())
                },
                Fact::InPerson(ok) => one(Step::STEP_IN_PERSON, *ok),
                Fact::Has(by) => pb::Fact {
                    through: by.as_ref().map(|t| through(p, t)).into(),
                    ..one(Step::STEP_HAS, by.is_some())
                },
                Fact::Rule(id, met) => pb::Fact {
                    rule_id: id.to_string(),
                    conditions: met.iter().map(|(c, met)| condition(*c, *met)).collect(),
                    ..one(Step::STEP_RULE, met.iter().any(|(_, met)| *met))
                },
                Fact::Proof(p, ok) => pb::Fact {
                    proof: proof(*p).into(),
                    ..one(Step::STEP_PROOF, *ok)
                },
            }
        };
        let had = why.had.iter().map(|g| pb::Had {
            role: pb::Through {
                role: g.role.to_string(),
                title: p.role_title(&g.role).unwrap_or_default().to_owned(),
                holder: holder(&g.to).into(),
                until: g.until.map(time).into(),
                why: g.why.clone(),
                ..Default::default()
            }
            .into(),
            ended_at: g.taken_at.or(g.until).map(time).into(),
            taken_by: some_id(g.taken_by),
            ..Default::default()
        });
        let contains = |r: &pb::Role| why.roles.iter().any(|role| role.to_string() == r.id);
        Response::ok(pb::WhyNotResponse {
            yes: why.yes,
            needs: why.needs.map(needed).unwrap_or_default().into(),
            facts: why.facts.iter().map(fact).collect(),
            roles: roles(p, now).into_iter().filter(contains).collect(),
            had: had.collect(),
            ..Default::default()
        })
    }

    async fn list_rules(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListRulesRequest>,
    ) -> ServiceResult<pb::ListRulesResponse> {
        let state = self.state(admin(&ctx)?.tenant).await?;
        let now = (self.0.now)();
        let here = stands(&ctx, now)?;
        let listed = |r: &Rule| pb::ListedRule {
            rule: rule(r).into(),
            concerns: some_ids(state.concerned(r, now)),
            made_by: some_id(r.made_by),
            made_at: time(r.made_at).into(),
            ..Default::default()
        };
        let obeys = |p: &Program| {
            let compares = p.heard.as_ref().map(|h| h.mode == Mode::Compare);
            pb::Obeys {
                program_id: p.id.clone(),
                program_name: p.name.clone(),
                connected: p.catalogue.accepted().is_some(),
                holds: compares == Some(false) && self.0.arrived(&state, p),
                compares: compares == Some(true),
                knows_where: p.knows_where,
                ..Default::default()
            }
        };
        let inside = |n: &&Network| n.is_around(&here);
        let networks = state.networks.iter();
        Response::ok(pb::ListRulesResponse {
            rules: state.rules.iter().map(listed).collect(),
            networks: networks.clone().map(network).collect(),
            programs: state.programs.iter().map(obeys).collect(),
            here: some_ids(networks.filter(inside).map(|n| n.id)),
            address: here
                .from
                .map(|a| a.to_canonical().to_string())
                .unwrap_or_default(),
            ..Default::default()
        })
    }

    async fn set_rule(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetRuleRequest>,
    ) -> ServiceResult<pb::SetRuleResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::SetRuleResponse::default())
    }

    async fn remove_rule(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveRuleRequest>,
    ) -> ServiceResult<pb::RemoveRuleResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::RemoveRuleResponse::default())
    }

    async fn set_network(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetNetworkRequest>,
    ) -> ServiceResult<pb::SetNetworkResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::SetNetworkResponse::default())
    }

    async fn remove_network(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveNetworkRequest>,
    ) -> ServiceResult<pb::RemoveNetworkResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::RemoveNetworkResponse::default())
    }

    async fn set_knows_where(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetKnowsWhereRequest>,
    ) -> ServiceResult<pb::SetKnowsWhereResponse> {
        self.change(&ctx, (&r.to_owned_message()).try_into())
            .await?;
        Response::ok(pb::SetKnowsWhereResponse::default())
    }
}
