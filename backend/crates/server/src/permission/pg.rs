//! Stores catalogues, own roles, grants, rules and networks in PostgreSQL, and
//! which state of its rights each program has.
//!
//! Who reads the state of rights has all of it from one moment: it is one
//! statement. Who changes them says for which state (`Tx::note`), and every
//! change counts that state up at its end (migration 0013).

use std::collections::BTreeSet;

use idp_core::kernel::{Kind, Note, Result, TenantId, Time, Uuid, async_trait, refusal};
use idp_core::permission::{
    self, Access, At, Bundle, Catalogue, Factor, Grant, Group, Heard, Holder, Key, KeyLimit, Level,
    Made, Mode, Network, OwnRole, Person, Program, PublicKey, RETIRED_LENGTH, RoleName, Rule,
    Sentence, State, Told, Unless, What, Whom,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sqlx::Row;
use sqlx::postgres::PgRow;

use super::json;
use crate::db::{Db, Tx};

pub struct Store(pub Db);

fn broken(what: &str) -> idp_core::kernel::Error {
    std::io::Error::other(format!("cannot read {what}")).into()
}

fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::Compare => "compare",
        Mode::Idp => "idp",
    }
}

/// Everything that rights depend on, in one statement. $2: what has ended
/// before counts as if it had never been. Times are microseconds.
const STATE: &str = "\
WITH epoch AS (SELECT epoch FROM installation), \
micros AS (SELECT 1000000::numeric AS n) \
SELECT t.rights_state, \
  (SELECT coalesce(json_agg(json_build_object('id', id, 'name', name, 'open', state = 'active', \
      'admin', is_admin) ORDER BY lower(name), id), '[]')::text \
   FROM accounts WHERE tenant_id = t.id) AS people, \
  (SELECT coalesce(json_agg(json_build_object('id', id, 'groups', groups) ORDER BY id), '[]')::text \
   FROM (SELECT i.id, array_agg(g.group_id) AS groups FROM invitations i \
         JOIN invitation_groups g ON g.tenant_id = i.tenant_id AND g.invitation_id = i.id \
         WHERE i.tenant_id = t.id AND i.expires_at > now() GROUP BY i.id) x) AS invited, \
  (SELECT coalesce(json_agg(json_build_object('id', g.id, 'name', g.name, 'members', \
      ARRAY(SELECT account_id FROM group_members m WHERE m.tenant_id = t.id AND m.group_id = g.id)) \
      ORDER BY lower(g.name), g.id), '[]')::text \
   FROM groups g WHERE g.tenant_id = t.id) AS groups, \
  (SELECT coalesce(json_agg(json_build_object('id', c.id, 'name', c.name, 'everybody', c.everybody, \
      'people', ARRAY(SELECT account_id FROM client_access a WHERE a.tenant_id = t.id AND a.client_id = c.id), \
      'groups', ARRAY(SELECT group_id FROM client_groups g WHERE g.tenant_id = t.id AND g.client_id = c.id), \
      'catalogue', (SELECT content::text FROM catalogues k WHERE k.tenant_id = t.id AND k.client_id = c.id), \
      'knows_where', EXISTS (SELECT FROM catalogues k WHERE k.tenant_id = t.id AND k.client_id = c.id \
                             AND k.knows_where), \
      'keys', ARRAY(SELECT key FROM client_secrets s WHERE s.tenant_id = t.id AND s.client_id = c.id \
                    AND key IS NOT NULL AND NOT EXISTS (SELECT FROM outpost_hosts h \
                        WHERE h.tenant_id = t.id AND h.client_id = c.id)), \
      'heard', (SELECT json_build_object('at', (extract(epoch FROM asked_at) * micros.n)::bigint, \
                    'has_epoch', has_epoch, 'has_version', has_version, 'epoch', epoch.epoch, \
                    'version', version, 'hash', encode(hash, 'hex'), 'mode', mode, \
                    'tells_where', tells_where, 'reads', reads) \
                FROM bundles b, epoch, micros WHERE b.tenant_id = t.id AND b.client_id = c.id)) \
      ORDER BY lower(c.name), c.id), '[]')::text \
   FROM clients c WHERE c.tenant_id = t.id) AS programs, \
  (SELECT coalesce(json_agg(json_build_object('id', id, 'program', client_id, 'name', name, \
      'actions', actions, 'made_with', made_with, \
      'gone_at', (extract(epoch FROM gone_at) * micros.n)::bigint) ORDER BY lower(name), id), '[]')::text \
   FROM own_roles, micros WHERE tenant_id = t.id AND coalesce(gone_at > $2, true)) AS own_roles, \
  (SELECT coalesce(json_agg(json_build_object('id', id, 'program', client_id, 'role', role, \
      'own_role', own_role, 'account', account_id, 'group', group_id, 'holder', program_id, \
      'used_at', (extract(epoch FROM used_at) * micros.n)::bigint, \
      'until', (extract(epoch FROM until) * micros.n)::bigint, 'why', why, 'given_by', given_by, \
      'given_at', (extract(epoch FROM given_at) * micros.n)::bigint, 'taken_by', taken_by, \
      'taken_at', (extract(epoch FROM taken_at) * micros.n)::bigint) ORDER BY given_at, id), '[]')::text \
   FROM (SELECT tenant_id, id, client_id, role, own_role, account_id, group_id, NULL AS program_id, \
             until, why, given_by, given_at, taken_by, taken_at, NULL::timestamptz AS used_at FROM grants \
         UNION ALL \
         SELECT tenant_id, id, client_id, role, own_role, NULL, NULL, program_id, \
             until, why, given_by, given_at, taken_by, taken_at, used_at FROM program_grants) g, micros \
   WHERE tenant_id = t.id AND coalesce(taken_at > $2, true) \
     AND coalesce(until > $2, true)) AS grants, \
  (SELECT coalesce(json_agg(json_build_object('id', id, 'name', name, 'who', who, 'accounts', accounts, \
      'groups', groups, 'level', level, 'actions', actions, 'programs', programs, 'networks', networks, \
      'signed_in', signed_in, 'lately', lately, 'made_by', made_by, \
      'made_at', (extract(epoch FROM made_at) * micros.n)::bigint) ORDER BY made_at, id), '[]')::text \
   FROM rules, micros WHERE tenant_id = t.id) AS rules, \
  (SELECT coalesce(json_agg(json_build_object('id', id, 'name', name, 'ranges', ranges) \
      ORDER BY lower(name), id), '[]')::text \
   FROM networks WHERE tenant_id = t.id) AS networks, \
  (SELECT coalesce(json_agg(json_build_object('id', a.id, 'owner', a.account_id, 'name', a.name, \
      'agent', a.is_agent, 'until', (extract(epoch FROM a.until) * micros.n)::bigint, \
      'secrets', (SELECT json_agg(json_build_object('hash', encode(s.hash, 'hex'), \
                      'until', (extract(epoch FROM s.until) * micros.n)::bigint) ORDER BY s.hash) \
                  FROM (SELECT a.secret, NULL::timestamptz UNION ALL SELECT a.old_secret, a.old_until \
                        UNION ALL SELECT token, expires_at FROM agent_tokens k WHERE k.tenant_id = t.id \
                            AND k.agent_id = a.id AND k.expires_at > now()) s (hash, until) \
                  WHERE s.hash IS NOT NULL), \
      'limits', (SELECT json_agg(json_build_object('program', client_id, 'level', level, \
                     'actions', actions) ORDER BY client_id) \
                 FROM agent_limits l WHERE l.tenant_id = t.id AND l.agent_id = a.id)) ORDER BY a.id), '[]')::text \
   FROM agents a, micros WHERE a.tenant_id = t.id AND coalesce(a.until > now(), true)) AS keys \
FROM tenants t WHERE t.id = $1";

/// A moment as the database writes it here.
#[derive(Clone, Copy, Deserialize)]
struct Micros(i64);

impl Micros {
    fn time(self) -> Result<Time> {
        Ok(Time::from_unix_timestamp_nanos(i128::from(self.0) * 1000)?)
    }
}

fn time(at: Option<Micros>) -> Result<Option<Time>> {
    at.map(Micros::time).transpose()
}

#[derive(Deserialize)]
struct PersonRow {
    id: Id,
    name: String,
    open: bool,
    admin: bool,
}

#[derive(Deserialize)]
struct InvitedRow {
    id: Id,
    groups: Vec<Id>,
}

#[derive(Deserialize)]
struct GroupRow {
    id: Id,
    name: String,
    members: Vec<Id>,
}

#[derive(Deserialize)]
struct ProgramRow {
    id: String,
    name: String,
    everybody: bool,
    people: Vec<Id>,
    groups: Vec<Id>,
    catalogue: Option<String>,
    knows_where: bool,
    keys: Vec<String>,
    heard: Option<HeardRow>,
}

#[derive(Deserialize)]
struct HeardRow {
    at: Micros,
    has_epoch: Option<i64>,
    has_version: Option<i64>,
    epoch: i64,
    version: i64,
    hash: String,
    mode: String,
    tells_where: bool,
    reads: i64,
}

#[derive(Deserialize)]
struct OwnRoleRow {
    id: Id,
    program: String,
    name: String,
    actions: BTreeSet<String>,
    made_with: i64,
    gone_at: Option<Micros>,
}

#[derive(Deserialize)]
struct GrantRow {
    id: Id,
    program: String,
    role: Option<String>,
    own_role: Option<Id>,
    account: Option<Id>,
    group: Option<Id>,
    /// Another program.
    holder: Option<String>,
    used_at: Option<Micros>,
    until: Option<Micros>,
    why: String,
    given_by: Option<Id>,
    given_at: Micros,
    taken_by: Option<Id>,
    taken_at: Option<Micros>,
}

#[derive(Deserialize)]
struct RuleRow {
    id: Id,
    name: String,
    who: String,
    accounts: Vec<Id>,
    groups: Vec<Id>,
    level: Option<String>,
    actions: Option<BTreeSet<String>>,
    programs: Option<BTreeSet<String>>,
    networks: Vec<Id>,
    signed_in: Option<String>,
    lately: bool,
    made_by: Option<Id>,
    made_at: Micros,
}

#[derive(Deserialize)]
struct NetworkRow {
    id: Id,
    name: String,
    ranges: Vec<String>,
}

#[derive(Deserialize)]
struct KeyRow {
    id: Id,
    owner: Id,
    name: String,
    agent: bool,
    until: Option<Micros>,
    secrets: Option<Vec<SecretRow>>,
    limits: Option<Vec<KeyLimitRow>>,
}

#[derive(Deserialize)]
struct SecretRow {
    hash: String,
    until: Option<Micros>,
}

#[derive(Deserialize)]
struct KeyLimitRow {
    program: String,
    level: Option<String>,
    actions: BTreeSet<String>,
}

/// An id out of JSON.
#[derive(Clone, Copy)]
struct Id(Uuid);

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Id, D::Error> {
        let text = String::deserialize(d)?;
        Uuid::parse_str(&text)
            .map(Id)
            .map_err(serde::de::Error::custom)
    }
}

fn ids(all: Vec<Id>) -> BTreeSet<Uuid> {
    all.into_iter().map(|id| id.0).collect()
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    let byte = |i| u8::from_str_radix(text.get(i..i + 2).unwrap_or_default(), 16);
    let bytes = (0..text.len()).step_by(2).map(byte);
    Ok(bytes.collect::<std::result::Result<_, _>>()?)
}

impl HeardRow {
    fn heard(self) -> Result<Heard> {
        let has = self.has_epoch.zip(self.has_version);
        Ok(Heard {
            at: self.at.time()?,
            has: has.map(|(epoch, version)| At { epoch, version }),
            is: At {
                epoch: self.epoch,
                version: self.version,
            },
            hash: unhex(&self.hash)?,
            mode: match self.mode.as_str() {
                "idp" => Mode::Idp,
                _ => Mode::Compare,
            },
            tells_where: self.tells_where,
            reads: self.reads,
        })
    }
}

impl KeyRow {
    fn key(self) -> Result<Key> {
        let secrets = self.secrets.unwrap_or_default().into_iter();
        let limits = self.limits.unwrap_or_default().into_iter();
        Ok(Key {
            id: self.id.0,
            owner: self.owner.0,
            name: self.name,
            agent: self.agent,
            until: time(self.until)?,
            secrets: secrets
                .map(|s| Ok((unhex(&s.hash)?, time(s.until)?)))
                .collect::<Result<_>>()?,
            limits: limits
                .map(|l| KeyLimit {
                    program: l.program,
                    level: match l.level.as_deref() {
                        Some("read") => Some(Level::Read),
                        Some("change") => Some(Level::Change),
                        _ => None,
                    },
                    actions: l.actions,
                })
                .collect(),
        })
    }
}

impl ProgramRow {
    fn program(self) -> Result<Program> {
        let catalogue = self.catalogue.map(|text| {
            let node = json::read(text.as_bytes());
            let read = node.as_ref().and_then(Catalogue::restore);
            read.ok_or_else(|| broken("a catalogue"))
        });
        let points = self.keys.iter().filter_map(|key| crate::sign::point(key));
        Ok(Program {
            id: self.id,
            name: self.name,
            access: Access {
                everybody: self.everybody,
                people: ids(self.people),
                groups: ids(self.groups),
            },
            catalogue: catalogue.transpose()?.unwrap_or_default(),
            own_roles: vec![],
            grants: vec![],
            knows_where: self.knows_where,
            heard: self.heard.map(HeardRow::heard).transpose()?,
            proves_with: points.map(|(x, y)| PublicKey { x, y }).collect(),
        })
    }
}

impl GrantRow {
    fn grant(self) -> Result<Grant> {
        Ok(Grant {
            id: self.id.0,
            role: match (self.role, self.own_role) {
                (Some(name), _) => RoleName::Program(name),
                (None, Some(id)) => RoleName::Own(id.0),
                (None, None) => return Err(broken("a grant")),
            },
            to: match (self.account, self.group, self.holder) {
                (Some(id), ..) => Holder::Person(id.0),
                (None, Some(id), _) => Holder::Group(id.0),
                (None, None, Some(id)) => Holder::Program(id),
                (None, None, None) => Holder::Everybody,
            },
            until: time(self.until)?,
            why: self.why,
            given_by: self.given_by.map(|id| id.0),
            given_at: self.given_at.time()?,
            taken_by: self.taken_by.map(|id| id.0),
            taken_at: time(self.taken_at)?,
            used_at: time(self.used_at)?,
        })
    }
}

impl RuleRow {
    /// A rule that cannot be read is an error and not left out: that would open
    /// what it closes (T41).
    fn rule(self) -> Result<Rule> {
        let broken = || broken("a rule");
        let people = self.accounts.iter().map(|id| Holder::Person(id.0));
        let groups = self.groups.iter().map(|id| Holder::Group(id.0));
        Ok(Rule {
            id: self.id.0,
            is: Sentence {
                name: self.name,
                who: match self.who.as_str() {
                    "everybody" => Whom::Everybody,
                    "these" => Whom::These(people.chain(groups).collect()),
                    "keys" => Whom::Keys,
                    _ => return Err(broken()),
                },
                what: match (self.level.as_deref(), self.actions) {
                    (Some("read"), None) => What::Everything,
                    (Some("change"), None) => What::From(Level::Change),
                    (Some("manage"), None) => What::From(Level::Manage),
                    (None, Some(actions)) => What::Actions(actions),
                    _ => return Err(broken()),
                },
                programs: self.programs,
                unless: Unless {
                    networks: ids(self.networks),
                    with: match self.signed_in.as_deref() {
                        None => None,
                        Some("second_factor") => Some(Factor::SecondFactor),
                        Some("passkey") => Some(Factor::Passkey),
                        Some(_) => return Err(broken()),
                    },
                    lately: self.lately,
                },
            },
            made_by: self.made_by.map(|id| id.0),
            made_at: self.made_at.time()?,
        })
    }
}

impl NetworkRow {
    fn network(self) -> Result<Network> {
        let ranges = self.ranges.iter().map(|r| Network::read_range(r));
        Ok(Network {
            id: self.id.0,
            name: self.name,
            ranges: ranges.collect::<Result<_>>()?,
        })
    }
}

async fn read_state(tx: &mut Tx, now: Time) -> Result<State> {
    let row = sqlx::query(STATE)
        .bind(tx.tenant().0)
        .bind(now - RETIRED_LENGTH)
        .fetch_one(tx.on())
        .await?;
    fn list<T: DeserializeOwned>(row: &PgRow, name: &str) -> Result<Vec<T>> {
        let text: String = row.try_get(name)?;
        Ok(serde_json::from_str(&text)?)
    }
    let people = list::<PersonRow>(&row, "people")?.into_iter();
    let invited = list::<InvitedRow>(&row, "invited")?.into_iter();
    let groups = list::<GroupRow>(&row, "groups")?.into_iter();
    let programs = list::<ProgramRow>(&row, "programs")?.into_iter();
    let mut programs: Vec<Program> = programs.map(ProgramRow::program).collect::<Result<_>>()?;
    for r in list::<OwnRoleRow>(&row, "own_roles")? {
        let role = OwnRole {
            id: r.id.0,
            name: r.name,
            actions: r.actions,
            made_with: r.made_with,
            gone_at: time(r.gone_at)?,
        };
        let whose = programs.iter_mut().find(|p| p.id == r.program);
        whose.ok_or_else(|| broken("a role"))?.own_roles.push(role);
    }
    for g in list::<GrantRow>(&row, "grants")? {
        let whose = programs.iter_mut().find(|p| p.id == g.program);
        let whose = whose.ok_or_else(|| broken("a grant"))?;
        whose.grants.push(g.grant()?);
    }
    let rules = list::<RuleRow>(&row, "rules")?.into_iter();
    let networks = list::<NetworkRow>(&row, "networks")?.into_iter();
    let keys = list::<KeyRow>(&row, "keys")?.into_iter();
    Ok(State {
        number: row.try_get("rights_state")?,
        people: people
            .map(|p| Person {
                id: p.id.0,
                name: p.name,
                open: p.open,
                admin: p.admin,
            })
            .collect(),
        invited: invited.map(|i| (i.id.0, ids(i.groups))).collect(),
        groups: groups
            .map(|g| Group {
                id: g.id.0,
                name: g.name,
                members: ids(g.members),
            })
            .collect(),
        programs,
        rules: rules.map(RuleRow::rule).collect::<Result<_>>()?,
        networks: networks.map(NetworkRow::network).collect::<Result<_>>()?,
        keys: keys.map(KeyRow::key).collect::<Result<_>>()?,
    })
}

async fn save_own_role(tx: &mut Tx, program: &str, r: &OwnRole) -> Result<()> {
    let actions: Vec<&String> = r.actions.iter().collect();
    sqlx::query(
        "INSERT INTO own_roles (tenant_id, id, client_id, name, actions, made_with, gone_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (tenant_id, id) DO UPDATE \
         SET name = $4, actions = $5, made_with = $6, gone_at = $7 WHERE own_roles.client_id = $3",
    )
    .bind(tx.tenant().0)
    .bind(r.id)
    .bind(program)
    .bind(&r.name)
    .bind(actions)
    .bind(r.made_with)
    .bind(r.gone_at)
    .execute(tx.on())
    .await?;
    Ok(())
}

async fn save_grant(tx: &mut Tx, program: &str, g: &Grant) -> Result<()> {
    let (role, own_role) = match &g.role {
        RoleName::Program(name) => (Some(name), None),
        RoleName::Own(id) => (None, Some(*id)),
    };
    let (account, group) = match &g.to {
        Holder::Person(id) => (Some(*id), None),
        Holder::Group(id) => (None, Some(*id)),
        Holder::Everybody => (None, None),
        Holder::Program(id) => return save_program_grant(tx, program, g, id).await,
    };
    // One that is there changes in one way only: it is taken.
    sqlx::query(
        "INSERT INTO grants (tenant_id, id, client_id, role, own_role, account_id, group_id, until, why, \
                             given_by, given_at, taken_by, taken_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
         ON CONFLICT (tenant_id, id) DO UPDATE SET taken_by = $12, taken_at = $13 \
         WHERE grants.client_id = $3 AND grants.taken_at IS NULL",
    )
    .bind(tx.tenant().0)
    .bind(g.id)
    .bind(program)
    .bind(role)
    .bind(own_role)
    .bind(account)
    .bind(group)
    .bind(g.until)
    .bind(&g.why)
    .bind(g.given_by)
    .bind(g.given_at)
    .bind(g.taken_by)
    .bind(g.taken_at)
    .execute(tx.on())
    .await?;
    Ok(())
}

/// The same for one that another program has. It has a table of its own, where
/// the version before this one does not take it for everybody's.
async fn save_program_grant(tx: &mut Tx, program: &str, g: &Grant, to: &str) -> Result<()> {
    let (role, own_role) = match &g.role {
        RoleName::Program(name) => (Some(name), None),
        RoleName::Own(id) => (None, Some(*id)),
    };
    sqlx::query(
        "INSERT INTO program_grants (tenant_id, id, client_id, role, own_role, program_id, until, why, \
                                     given_by, given_at, taken_by, taken_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
         ON CONFLICT (tenant_id, id) DO UPDATE SET taken_by = $11, taken_at = $12 \
         WHERE program_grants.client_id = $3 AND program_grants.taken_at IS NULL",
    )
    .bind(tx.tenant().0)
    .bind(g.id)
    .bind(program)
    .bind(role)
    .bind(own_role)
    .bind(to)
    .bind(g.until)
    .bind(&g.why)
    .bind(g.given_by)
    .bind(g.given_at)
    .bind(g.taken_by)
    .bind(g.taken_at)
    .execute(tx.on())
    .await?;
    Ok(())
}

async fn save_rule(tx: &mut Tx, r: &Rule) -> Result<()> {
    let (mut accounts, mut groups) = (vec![], vec![]);
    let who = match &r.is.who {
        Whom::Everybody => "everybody",
        Whom::Keys => "keys",
        Whom::These(all) => {
            for one in all {
                match one {
                    Holder::Person(id) => accounts.push(*id),
                    Holder::Group(id) => groups.push(*id),
                    Holder::Everybody | Holder::Program(_) => {}
                }
            }
            "these"
        }
    };
    let list = |all: &BTreeSet<String>| all.iter().cloned().collect::<Vec<_>>();
    let (level, actions) = match &r.is.what {
        What::Everything | What::From(Level::Read) => (Some("read"), None),
        What::From(Level::Change) => (Some("change"), None),
        What::From(Level::Manage) => (Some("manage"), None),
        What::Actions(actions) => (None, Some(list(actions))),
    };
    sqlx::query(
        "INSERT INTO rules (tenant_id, id, name, who, accounts, groups, level, actions, programs, networks, \
                            signed_in, lately, made_by, made_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
         ON CONFLICT (tenant_id, id) DO UPDATE SET name = $3, who = $4, accounts = $5, groups = $6, \
             level = $7, actions = $8, programs = $9, networks = $10, signed_in = $11, lately = $12",
    )
    .bind(tx.tenant().0)
    .bind(r.id)
    .bind(&r.is.name)
    .bind(who)
    .bind(accounts)
    .bind(groups)
    .bind(level)
    .bind(actions)
    .bind(r.is.programs.as_ref().map(list))
    .bind(r.is.unless.networks.iter().copied().collect::<Vec<_>>())
    .bind(r.is.unless.with.map(|with| match with {
        Factor::Passkey => "passkey",
        _ => "second_factor",
    }))
    .bind(r.is.unless.lately)
    .bind(r.made_by)
    .bind(r.made_at)
    .execute(tx.on())
    .await?;
    Ok(())
}

async fn save_network(tx: &mut Tx, n: &Network) -> Result<()> {
    let ranges: Vec<String> = n.ranges.iter().map(ToString::to_string).collect();
    sqlx::query(
        "INSERT INTO networks (tenant_id, id, name, ranges) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (tenant_id, id) DO UPDATE SET name = $3, ranges = $4",
    )
    .bind(tx.tenant().0)
    .bind(n.id)
    .bind(&n.name)
    .bind(ranges)
    .execute(tx.on())
    .await?;
    Ok(())
}

async fn save_program(tx: &mut Tx, before: &Program, after: &Program, now: Time) -> Result<()> {
    let new = before.differs(after, now);
    if new.catalogue {
        sqlx::query(
            "INSERT INTO catalogues (tenant_id, client_id, content) VALUES ($1, $2, $3::json) \
             ON CONFLICT (tenant_id, client_id) DO UPDATE SET content = excluded.content",
        )
        .bind(tx.tenant().0)
        .bind(&after.id)
        .bind(after.catalogue.to_node().to_string())
        .execute(tx.on())
        .await?;
    }
    for (old, name) in new.renamed {
        // As they are at this moment: the state has not locked them.
        sqlx::query(
            "UPDATE agent_limits SET actions = array_append(array_remove(array_remove(actions, $3), $4), $4) \
             WHERE tenant_id = $1 AND client_id = $2 AND $3 = ANY(actions)",
        )
        .bind(tx.tenant().0)
        .bind(&after.id)
        .bind(old)
        .bind(name)
        .execute(tx.on())
        .await?;
    }
    if new.knows_where {
        sqlx::query(
            "UPDATE catalogues SET knows_where = $3 WHERE tenant_id = $1 AND client_id = $2",
        )
        .bind(tx.tenant().0)
        .bind(&after.id)
        .bind(after.knows_where)
        .execute(tx.on())
        .await?;
    }
    for role in new.own_roles {
        save_own_role(tx, &after.id, role).await?;
    }
    // First what is taken: of the same role there is only one at a time.
    let (taken, given): (Vec<_>, Vec<_>) = new.grants.iter().partition(|g| g.taken_at.is_some());
    for grant in taken.into_iter().chain(given) {
        save_grant(tx, &after.id, grant).await?;
    }
    Ok(())
}

#[async_trait]
impl permission::Store for Store {
    async fn state(&self, t: TenantId, now: Time) -> Result<State> {
        read_state(&mut self.0.tenant(t).await?, now).await
    }

    async fn save(&self, t: TenantId, before: &State, after: &State, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        let programs: Vec<_> = before.new_programs(after).collect();
        for (_, program) in &programs {
            // Whoever signs in there at this moment waits, and is weighed again
            // (provider/pg.rs, `offer`).
            let there = "SELECT FROM clients WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE";
            let there = sqlx::query(there).bind(t.0).bind(&program.id);
            if there.fetch_optional(tx.on()).await?.is_none() {
                return Err(refusal(Kind::NotFound, "there is no such program"));
            }
        }
        // First of all: nothing below is right for another state.
        tx.note(note).await?;
        for (old, new) in programs {
            save_program(&mut tx, old, new, note.at).await?;
        }
        let (networks, rules) = (before.new_networks(after), before.new_rules(after));
        for network in networks.set {
            save_network(&mut tx, network).await?;
        }
        for rule in rules.set {
            save_rule(&mut tx, rule).await?;
        }
        for (sql, gone) in [
            (
                "DELETE FROM rules WHERE tenant_id = $1 AND id = ANY($2)",
                rules.gone,
            ),
            (
                "DELETE FROM networks WHERE tenant_id = $1 AND id = ANY($2)",
                networks.gone,
            ),
        ] {
            if !gone.is_empty() {
                sqlx::query(sql)
                    .bind(t.0)
                    .bind(gone)
                    .execute(tx.on())
                    .await?;
            }
        }
        tx.commit().await
    }

    async fn bundle(
        &self,
        t: TenantId,
        program: &str,
        (told, now): (Told, Time),
        make: &(dyn for<'a> Fn(&'a State) -> Result<Option<Made>> + Sync),
    ) -> Result<Option<(At, Bundle)>> {
        let mut tx = self.0.tenant(t).await?;
        // One after the other: who comes second reads what is there by then, so
        // a higher version is never an older state.
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('bundle ' || $1 || ' ' || $2, 0))",
        )
        .bind(t.0.to_string())
        .bind(program)
        .execute(tx.on())
        .await?;
        let state = read_state(&mut tx, now).await?;
        let Some(Made { bundle, hash }) = make(&state)? else {
            return Ok(None);
        };
        let version: i64 = sqlx::query_scalar(
            "INSERT INTO bundles AS b (tenant_id, client_id, version, hash, asked_at, has_epoch, \
                                       has_version, mode, tells_where, reads) \
             VALUES ($1, $2, 1, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (tenant_id, client_id) DO UPDATE SET \
                 version = b.version + (b.hash <> excluded.hash)::int, hash = excluded.hash, \
                 asked_at = greatest(b.asked_at, excluded.asked_at), has_epoch = excluded.has_epoch, \
                 has_version = excluded.has_version, mode = excluded.mode, \
                 tells_where = excluded.tells_where, reads = excluded.reads \
             RETURNING version",
        )
        .bind(t.0)
        .bind(program)
        .bind(hash)
        .bind(now)
        .bind(told.has.map(|at| at.epoch))
        .bind(told.has.map(|at| at.version))
        .bind(mode_word(told.mode))
        .bind(told.tells_where)
        .bind(told.reads)
        .fetch_one(tx.on())
        .await?;
        let epoch: i64 = sqlx::query_scalar("SELECT epoch FROM installation")
            .fetch_one(tx.on())
            .await?;
        tx.commit().await?;
        Ok(Some((At { epoch, version }, bundle)))
    }

    async fn used(&self, t: TenantId, program: &str, by: &[&str], now: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query(
            "UPDATE program_grants SET used_at = $4 WHERE tenant_id = $1 AND client_id = $2 \
             AND program_id = ANY($3) AND taken_at IS NULL AND coalesce(until > $4, true)",
        )
        .bind(t.0)
        .bind(program)
        .bind(by)
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn end_what_is_over(&self, t: TenantId, since: Time, now: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query(
            "DELETE FROM service_sessions s WHERE s.tenant_id = $1 AND s.client_id IN \
                 (SELECT client_id FROM grants WHERE tenant_id = $1 AND taken_at IS NULL \
                  AND until > $2 AND until <= $3) \
             AND NOT may_use(s.tenant_id, s.client_id, s.account_id)",
        )
        .bind(t.0)
        .bind(since)
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use idp_core::kernel::{Duration, Origin};
    use idp_core::permission::{Change, Fetched, Give, Node, Received, Service};
    use idp_core::provider::Store as _;

    use super::*;
    use crate::db::testdb;

    const NOTES: &str = r#"{"manifest":1,"software":"field_notes","version":1,"title":"Field Notes",
        "actions":{"page.read":{"title":"Read pages","level":"read"},
                   "people.manage":{"title":"Manage people","level":"manage"}},
        "roles":{"reader":{"title":"Reader","actions":["page.read"],"everyone":true},
                 "admin":{"title":"Administrator","includes":["reader"],"actions":["people.manage"]}}}"#;

    const ISSUER: &str = "https://id.example.org";

    /// Real time: the database decides by its own whether a role has ended.
    fn now() -> Time {
        crate::now()
    }

    fn service(db: &Db) -> Service {
        Service {
            store: Arc::new(Store(db.clone())),
            hash: crate::secrets::digest,
            now,
            new_id: Uuid::now_v7,
        }
    }

    async fn run(db: &Db, t: TenantId, sql: &'static str, ids: &[Uuid]) {
        let mut tx = db.tenant(t).await.unwrap();
        let mut query = sqlx::query(sql).bind(t.0);
        for id in ids {
            query = query.bind(*id);
        }
        query.execute(tx.on()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn one<T>(db: &Db, t: TenantId, sql: &'static str) -> T
    where
        T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
    }

    /// Somebody who is signed in at Field Notes, in one browser.
    async fn person(db: &Db, t: TenantId) -> Uuid {
        let id = Uuid::now_v7();
        for sql in [
            "INSERT INTO accounts (tenant_id, id, version, state, name, is_admin, created_at) \
             VALUES ($1, $2, 1, 'active', 'Ada', false, now())",
            "INSERT INTO sessions (tenant_id, id, account_id, token, created_at, used_at, expires_at, \
                                   signed_in_at, methods, browser, address) \
             VALUES ($1, $2, $2, uuid_send($2), now(), now(), now(), now(), '{password}', '', '')",
            "INSERT INTO service_sessions (tenant_id, id, session_id, account_id, client_id, live, acr, \
                                           amr, signed_in_at, created_at, expires_at) \
             VALUES ($1, $2, $2, $2, 'notes', true, '1', '{pwd}', now(), now(), now())",
        ] {
            run(db, t, sql, &[id]).await;
        }
        id
    }

    async fn tenant(db: &Db, name: &str) -> TenantId {
        let t = testdb::tenant(db, name).await;
        run(
            db,
            t,
            "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                  algorithm, proof, pkce_optional, created_at, icon) \
             VALUES ($1, 'notes', 1, 'Field Notes', '{}', '{}', false, 'ES256', 'secret', false, now(), '')",
            &[],
        )
        .await;
        t
    }

    fn give(role: &str, to: Holder, until: Option<Time>) -> Change {
        Change::Give(Give {
            program: "notes".into(),
            role: RoleName::Program(role.into()),
            to,
            until,
            why: "a \"reason\"".into(),
        })
    }

    fn kind<T>(r: Result<T>) -> Option<Kind> {
        r.err().and_then(|e| e.kind())
    }

    /// What is saved comes back, every change counts once, and whoever looked
    /// at another state is refused (FR-306).
    #[tokio::test]
    async fn changes() {
        testdb::with(async |db| {
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let ada = person(&db, t).await;
            let notes = json::read(NOTES.as_bytes()).unwrap();
            let state = async || s.state(t).await.unwrap();
            let me = |seen| Origin {
                seen,
                ..Origin::person(ada, "::1")
            };

            let received = s.receive(t, ("notes", "::1"), &notes).await.unwrap();
            assert_eq!(received, permission::Received::Accepted(1));
            let first = state().await;
            assert_eq!(
                first.programs[0].catalogue.accepted().unwrap().to_node(),
                notes
            );
            s.receive(t, ("notes", "::1"), &notes).await.unwrap();
            assert_eq!(
                state().await,
                first,
                "sent again at every start, and nothing happens"
            );

            let own = Change::SetOwnRole {
                program: "notes".into(),
                id: None,
                name: "Night".into(),
                actions: ["page.read".into()].into(),
            };
            s.change(t, &me(None), &own).await.unwrap();
            let until = now() + Duration::days(3);
            for c in [
                give("reader", Holder::Person(ada), None),
                give("reader", Holder::Person(ada), Some(until)),
                give("admin", Holder::Everybody, None),
            ] {
                let before = state().await;
                s.change(t, &me(Some(before.number)), &c).await.unwrap();
                let after = state().await;
                assert_eq!(after.number, before.number + 1);
                let refused = s.change(t, &me(Some(before.number)), &c).await;
                assert_eq!(kind(refused), Some(Kind::Conflict));
                assert_eq!(state().await, after);
            }
            let after = state().await;
            let p = &after.programs[0];
            let holds: Vec<_> = p.grants.iter().filter(|g| g.holds(now())).collect();
            assert_eq!((p.own_roles.len(), p.grants.len(), holds.len()), (1, 3, 2));
            assert_eq!(
                holds[0].until.unwrap().unix_timestamp(),
                until.unix_timestamp()
            );
            assert_eq!(
                (holds[0].given_by, holds[0].why.as_str()),
                (Some(ada), "a \"reason\"")
            );
            let role = Change::RemoveOwnRole(p.own_roles[0].id);
            s.change(t, &me(None), &role).await.unwrap();
            assert!(state().await.programs[0].own_roles[0].gone_at.is_some());

            // Two at once, each fine by itself: one gets through.
            let (old, by) = (state().await, me(Some(state().await.number)));
            let holds = old.programs[0].grants.iter().filter(|g| g.holds(now()));
            let takes: Vec<Change> = holds.map(|g| Change::Take(g.id)).collect();
            let (a, b) = tokio::join!(s.change(t, &by, &takes[0]), s.change(t, &by, &takes[1]));
            assert!(a.is_ok() != b.is_ok());
            assert_eq!(kind(a).or(kind(b)), Some(Kind::Conflict));
            assert_eq!(state().await.number, old.number + 1);
        })
        .await;
    }

    /// Rules and networks come back as they were saved, and reach a program.
    #[tokio::test]
    async fn rules() {
        testdb::with(async |db| {
            let sql = "INSERT INTO installation (proof) VALUES ('')";
            sqlx::query(sql).execute(db.no_tenant()).await.unwrap();
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let ada = person(&db, t).await;
            let g = Uuid::now_v7();
            run(&db, t, "INSERT INTO groups (tenant_id, id, name) VALUES ($1, $2, 'family')", &[g]).await;
            let notes = json::read(NOTES.as_bytes()).unwrap();
            s.receive(t, ("notes", ""), &notes).await.unwrap();
            let me = Origin::person(ada, "::1");
            let state = async || s.state(t).await.unwrap();
            let make = async |c: Change| s.change(t, &me, &c).await;

            let home = Change::SetNetwork {
                id: None,
                name: "Home".into(),
                ranges: ["192.168.0.0/16", "fd00::/8"].map(|r| r.parse().unwrap()).into(),
            };
            make(home).await.unwrap();
            let home = state().await.networks[0].clone();
            let first = Sentence {
                name: "Managing from home".into(),
                who: Whom::Everybody,
                what: What::From(Level::Manage),
                programs: None,
                unless: Unless {
                    networks: [home.id].into(),
                    with: Some(Factor::Passkey),
                    lately: false,
                },
            };
            let second = Sentence {
                name: "Reading".into(),
                who: Whom::These([Holder::Person(ada), Holder::Group(g)].into()),
                what: What::Actions(["page.read".into()].into()),
                programs: Some(["notes".into()].into()),
                unless: Unless {
                    with: Some(Factor::SecondFactor),
                    lately: true,
                    ..Unless::default()
                },
            };
            let third = Sentence {
                name: "Keys".into(),
                who: Whom::Keys,
                what: What::Everything,
                programs: None,
                unless: Unless::default(),
            };
            let all = [first, second, third];
            for is in all.clone() {
                let before = state().await.number;
                make(Change::SetRule { id: None, is }).await.unwrap();
                assert_eq!(state().await.number, before + 1);
            }
            let there = state().await.rules;
            let saved: Vec<_> = there.iter().map(|r| r.is.clone()).collect();
            assert_eq!(saved, all);
            assert_eq!(there[0].made_by, Some(ada));

            let mut other = all[0].clone();
            other.what = What::From(Level::Change);
            let id = Some(there[0].id);
            make(Change::SetRule { id, is: other.clone() }).await.unwrap();
            assert_eq!(state().await.rules[0], Rule { is: other, ..there[0].clone() });
            let knows = Change::KnowsWhere {
                program: "notes".into(),
                yes: true,
            };
            make(knows).await.unwrap();
            assert!(state().await.programs[0].knows_where);
            // A manifest that comes later leaves it as it is.
            let newer = NOTES.replace(r#""version":1"#, r#""version":2"#);
            let newer = json::read(newer.as_bytes()).unwrap();
            s.receive(t, ("notes", ""), &newer).await.unwrap();
            assert!(state().await.programs[0].knows_where);

            let told = Told {
                has: None,
                mode: Mode::Idp,
                tells_where: true,
                reads: 1,
            };
            let Fetched::New(text) = s.fetch((t, ISSUER), "notes", told).await.unwrap() else {
                panic!("nothing new");
            };
            for part in [
                r#""network":["192.168.0.0/16","fd00::/8"]"#,
                r#""signed_in_with":"second_factor""#,
                r#""who":"keys""#,
            ] {
                assert!(text.contains(part), "{part} in {text}");
            }
            assert!(state().await.programs[0].heard.as_ref().unwrap().tells_where);

            assert_eq!(
                kind(make(Change::RemoveNetwork(home.id)).await),
                Some(Kind::Precondition)
            );
            for r in &there {
                make(Change::RemoveRule(r.id)).await.unwrap();
            }
            make(Change::RemoveNetwork(home.id)).await.unwrap();
            let after = state().await;
            assert_eq!((after.rules.len(), after.networks.len()), (0, 0));
            let logged = "SELECT string_agg(after, '|' ORDER BY number) FROM audit WHERE action = 'rule.set'";
            let logged: String = one(&db, t, logged).await;
            let begin = format!(
                "rule:{} everybody; level:manage; all programs; unless network:{} or passkey; Managing from home; ",
                there[0].id, home.id
            );
            assert!(logged.starts_with(&begin), "{logged}");
        })
        .await;
    }

    /// What counts as a change of rights, and what does not.
    #[tokio::test]
    async fn what_counts() {
        testdb::with(async |db| {
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let ada = person(&db, t).await;
            let g = Uuid::now_v7();
            for (sql, ids, expected) in [
                ("UPDATE accounts SET version = 2, name = name WHERE tenant_id = $1", &[][..], 0),
                ("UPDATE accounts SET name = 'Ada E.' WHERE tenant_id = $1", &[], 1),
                ("UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1", &[], 1),
                ("UPDATE accounts SET is_admin = true WHERE tenant_id = $1", &[], 1),
                ("INSERT INTO groups (tenant_id, id, name) VALUES ($1, $2, 'family')", &[g], 1),
                ("INSERT INTO group_members (tenant_id, group_id, account_id) VALUES ($1, $2, $3)", &[g, ada], 1),
                ("INSERT INTO client_groups (tenant_id, client_id, group_id) VALUES ($1, 'notes', $2)", &[g], 1),
                ("UPDATE clients SET version = 2, everybody = false WHERE tenant_id = $1", &[], 0),
                ("UPDATE clients SET everybody = true WHERE tenant_id = $1", &[], 1),
                (
                    "INSERT INTO invitations (tenant_id, id, token, email, created_by, created_at, expires_at) \
                     VALUES ($1, $2, '', '', $2, now(), now())",
                    &[g],
                    0,
                ),
                (
                    "INSERT INTO invitation_groups (tenant_id, invitation_id, group_id) VALUES ($1, $2, $2)",
                    &[g],
                    1,
                ),
                ("INSERT INTO networks (tenant_id, id, name, ranges) VALUES ($1, $2, 'home', '{}')", &[g], 1),
                ("UPDATE networks SET ranges = '{::/0}' WHERE tenant_id = $1", &[], 1),
                ("DELETE FROM networks WHERE tenant_id = $1", &[], 1),
                ("DELETE FROM groups WHERE tenant_id = $1", &[], 1),
                ("DELETE FROM accounts WHERE tenant_id = $1", &[], 1),
            ] {
                let before = s.state(t).await.unwrap().number;
                run(&db, t, sql, ids).await;
                let after = s.state(t).await.unwrap().number;
                assert_eq!(after - before, expected, "{sql}");
            }
        })
        .await;
    }

    /// FR-307: SQL and the core say the same about who may use a program, and
    /// whoever may not any more is signed out there.
    #[tokio::test]
    async fn who_may_use_it() {
        testdb::with(async |db| {
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let keys = crate::seal::Keys::parse(&crate::seal::Keys::new_line()).unwrap();
            let programs = crate::provider::pg::Store(db.clone(), std::sync::Arc::new(keys));
            let notes = json::read(NOTES.as_bytes()).unwrap();
            s.receive(t, ("notes", ""), &notes).await.unwrap();
            let g = Uuid::now_v7();
            run(&db, t, "INSERT INTO groups (tenant_id, id, name) VALUES ($1, $2, 'work')", &[g]).await;
            let me = Origin::command();
            let soon = || Some(now() + Duration::seconds(2));
            for (what, to, until) in [
                ("somebody", None, None),
                ("a group", Some(Holder::Group(g)), None),
                ("everybody", Some(Holder::Everybody), None),
                ("for a moment", None, soon()),
            ] {
                let ada = person(&db, t).await;
                run(&db, t, "INSERT INTO group_members (tenant_id, group_id, account_id) VALUES ($1, $2, $3)", &[g, ada]).await;
                let agree = async |expected: bool| {
                    let state = s.state(t).await.unwrap();
                    let core = state.let_in(&state.programs[0], &ada.into(), now()).next().is_some();
                    let program = programs.client(t, "notes").await.unwrap().unwrap();
                    let its = program.may_use(&idp_core::provider::Person {
                        id: ada,
                        name: String::new(),
                        username: None,
                        language: None,
                        email: String::new(),
                        groups: vec![(g, "work".into())],
                    });
                    let mut tx = db.tenant(t).await.unwrap();
                    let sql: bool = sqlx::query_scalar("SELECT may_use($1, 'notes', $2)")
                        .bind(t.0)
                        .bind(ada)
                        .fetch_one(tx.on())
                        .await
                        .unwrap();
                    assert_eq!((core, its, sql), (expected, expected, expected), "{what}");
                };
                let there = "SELECT count(*) FROM service_sessions";
                agree(false).await;
                let to = to.unwrap_or(Holder::Person(ada));
                s.change(t, &me, &give("admin", to.clone(), until)).await.unwrap();
                agree(true).await;
                // Another role as well: one may go.
                s.change(t, &me, &give("reader", to.clone(), until)).await.unwrap();
                let ids = async || {
                    let state = s.state(t).await.unwrap();
                    let all = state.programs[0].grants.iter().filter(|g| g.holds(now()));
                    all.map(|g| g.id).collect::<Vec<_>>()
                };
                let all = ids().await;
                assert_eq!(all.len(), 2, "{what}");
                if until.is_some() {
                    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
                    agree(false).await;
                    s.tidy(t).await.unwrap();
                } else {
                    s.change(t, &me, &Change::Take(all[0])).await.unwrap();
                    agree(true).await;
                    assert_eq!(one::<i64>(&db, t, there).await, 1, "{what}");
                    // Given anew: taken and given in one.
                    let again = give(if all.len() == 2 { "reader" } else { "admin" }, to.clone(), None);
                    s.change(t, &me, &again).await.unwrap();
                    assert_eq!(one::<i64>(&db, t, there).await, 1, "{what}: still there");
                    for id in ids().await {
                        s.change(t, &me, &Change::Take(id)).await.unwrap();
                    }
                    agree(false).await;
                }
                assert_eq!(one::<i64>(&db, t, there).await, 0, "{what}: signed out");
                run(&db, t, "DELETE FROM accounts WHERE tenant_id = $1", &[]).await;
            }
        })
        .await;
    }

    /// FR-308: the version goes up when something is different, and only then.
    #[tokio::test]
    async fn bundles() {
        testdb::with(async |db| {
            let sql = "INSERT INTO installation (proof) VALUES ('')";
            sqlx::query(sql).execute(db.no_tenant()).await.unwrap();
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let ada = person(&db, t).await;
            let told = |has| Told {
                has,
                mode: Mode::Idp,
                tells_where: false,
                reads: 1,
            };
            assert_eq!(
                s.fetch((t, ISSUER), "notes", told(None)).await.unwrap(),
                Fetched::Nothing
            );
            let notes = json::read(NOTES.as_bytes()).unwrap();
            s.receive(t, ("notes", ""), &notes).await.unwrap();
            let fetch = async |has| match s.fetch((t, ISSUER), "notes", told(has)).await.unwrap() {
                Fetched::New(text) => {
                    let node = json::read(text.as_bytes()).unwrap();
                    let number = |name| node.get(name).and_then(Node::as_number).unwrap();
                    (
                        Some(text),
                        At {
                            epoch: number("epoch"),
                            version: number("version"),
                        },
                    )
                }
                Fetched::Same(at) => (None, at),
                Fetched::Nothing => panic!("nothing"),
            };
            let arrived = async || {
                let state = s.state(t).await.unwrap();
                s.arrived(&state, &state.programs[0])
            };
            let (text, first) = fetch(None).await;
            assert_eq!(first.version, 1);
            assert!(!arrived().await);
            assert_eq!(fetch(Some(first)).await, (None, first));
            assert!(arrived().await);
            assert_eq!(
                fetch(None).await,
                (text, first),
                "the same letter by letter"
            );

            // Somebody else's name does not matter.
            run(
                &db,
                t,
                "UPDATE accounts SET name = 'Eve' WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert_eq!(fetch(Some(first)).await.1, first);
            let role = give("admin", Holder::Person(ada), None);
            s.change(t, &Origin::command(), &role).await.unwrap();
            assert!(!arrived().await);
            let (text, second) = fetch(Some(first)).await;
            assert_eq!(second.version, 2);
            assert!(text.unwrap().contains(&ada.to_string()));

            // Many at once get the same one.
            run(
                &db,
                t,
                "UPDATE accounts SET is_admin = true WHERE tenant_id = $1",
                &[],
            )
            .await;
            let all = tokio::join!(
                fetch(Some(second)),
                fetch(Some(second)),
                fetch(Some(second))
            );
            assert!([all.0.1, all.1.1, all.2.1].iter().all(|at| at.version == 3));
        })
        .await;
    }

    /// FR-503: keys come with the rights, to a program that understands them, and
    /// go along when an action gets another name.
    #[tokio::test]
    async fn keys() {
        testdb::with(async |db| {
            let sql = "INSERT INTO installation (proof) VALUES ('')";
            sqlx::query(sql).execute(db.no_tenant()).await.unwrap();
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let (ada, id) = (person(&db, t).await, Uuid::now_v7());
            let notes = json::read(NOTES.as_bytes()).unwrap();
            s.receive(t, ("notes", ""), &notes).await.unwrap();
            let open = "UPDATE clients SET everybody = true WHERE tenant_id = $1";
            run(&db, t, open, &[]).await;
            let fetch = async |reads| {
                let told = Told {
                    has: None,
                    mode: Mode::Idp,
                    tells_where: false,
                    reads,
                };
                match s.fetch((t, ISSUER), "notes", told).await.unwrap() {
                    Fetched::New(text) => text,
                    other => panic!("{other:?}"),
                }
            };
            let old = fetch(1).await;
            assert!(!s.state(t).await.unwrap().programs[0].knows_keys());
            assert!(fetch(2).await.ends_with(r#""rules":[],"keys":{}}"#));
            let state = s.state(t).await.unwrap();
            assert!(state.programs[0].knows_keys());

            let mut ear = db.listen("rights").await.unwrap();
            // The other tests ring the same bell.
            let mut rings = async || {
                let ours = async { while ear.next().await.unwrap() != t.0.to_string() {} };
                let heard = tokio::time::timeout(std::time::Duration::from_secs(5), ours).await;
                heard.expect("at once");
            };
            for sql in [
                "INSERT INTO agents (tenant_id, id, version, account_id, name, is_agent, created_at, until, \
                                     secret, old_secret, old_until) \
                 VALUES ($1, $2, 1, $3, 'claude', true, now(), now() + interval '1 day', '\\x01ff', '\\x02', \
                         now() - interval '1 s')",
                "INSERT INTO agent_limits (tenant_id, agent_id, client_id, level, actions) \
                 SELECT $1, $2, 'notes', 'read', '{people.manage}' WHERE $3 IS NOT NULL",
            ] {
                run(&db, t, sql, &[id, ada]).await;
                rings().await;
            }
            let after = s.state(t).await.unwrap();
            assert_eq!(after.number, state.number, "no change of rights");
            let text = fetch(2).await;
            for part in [
                format!(r#""{}":{{"sub":"{ada}","name":"claude","agent":true,"until":"#, id.simple()),
                r#""actions":["page.read","people.manage"],"secrets":[{"hash":"01ff"}]}"#.to_owned(),
            ] {
                assert!(text.contains(&part), "{part} in {text}");
            }
            assert_eq!(fetch(1).await, old.replace(r#""version":1,"manifest""#, r#""version":2,"manifest""#));

            // A token of a connection comes the same way, until it is over.
            let token = "INSERT INTO agent_tokens (tenant_id, token, agent_id, refreshes, made_at, expires_at) \
                 VALUES ($1, '\\x03', $2, false, now(), now() + interval '1 h'), \
                        ($1, '\\x04', $2, false, now(), now()), ($1, '\\x05', $2, true, now(), NULL)";
            run(&db, t, token, &[id]).await;
            rings().await;
            let text = fetch(2).await;
            assert!(text.contains(r#"{"hash":"01ff"},{"hash":"03","until":"#), "{text}");
            assert!(!text.contains(r#""hash":"04""#) && !text.contains(r#""hash":"05""#));

            // One that follows another wakes nobody, and is there for whoever asks.
            let mut others = db.listen("rights").await.unwrap();
            for sql in [
                "INSERT INTO agent_tokens (tenant_id, token, agent_id, refreshes, parent, made_at, expires_at) \
                 VALUES ($1, '\\x06', $2, false, '\\x05', now(), now() + interval '1 h')",
                "SELECT pg_notify('rights', 'after ' || $1::text) WHERE $2 IS NOT NULL",
            ] {
                run(&db, t, sql, &[id]).await;
            }
            let after = format!("after {}", t.0);
            let mut heard = vec![];
            while heard.last() != Some(&after) {
                heard.push(others.next().await.unwrap());
            }
            assert!(!heard.contains(&t.0.to_string()), "{heard:?}");
            assert!(fetch(2).await.contains(r#""hash":"06""#));

            // An action gets another name, and an older image goes on beside it.
            let newer = NOTES
                .replace(r#""version":1"#, r#""version":2"#)
                .replace("people.manage", "people.run")
                .replace(r#""actions":{"page"#, r#""renamed":{"people.manage":"people.run"},"actions":{"page"#);
            let newer = json::read(newer.as_bytes()).unwrap();
            let received = s.receive(t, ("notes", ""), &newer).await.unwrap();
            assert_eq!(received, Received::Accepted(2));
            rings().await;
            let chosen = "SELECT array_to_string(actions, ' ') FROM agent_limits";
            assert_eq!(one::<String>(&db, t, chosen).await, "people.run");
            let text = fetch(2).await;
            assert!(text.contains(r#""actions":["page.read","people.manage","people.run"]"#), "{text}");

            run(&db, t, "UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1", &[]).await;
            assert!(fetch(2).await.ends_with(r#""keys":{}}"#), "it ends with its owner");
        })
        .await;
    }

    /// FR-1605, FR-1611: a role of another program comes back as it was saved, and
    /// it and its key reach the program.
    #[tokio::test]
    async fn programs() {
        testdb::with(async |db| {
            let sql = "INSERT INTO installation (proof) VALUES ('')";
            sqlx::query(sql).execute(db.no_tenant()).await.unwrap();
            let (s, t) = (service(&db), tenant(&db, "a").await);
            let notes = json::read(NOTES.as_bytes()).unwrap();
            s.receive(t, ("notes", ""), &notes).await.unwrap();
            for sql in [
                "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                      algorithm, proof, pkce_optional, created_at, icon) \
                 VALUES ($1, 'digest', 1, 'Digest', '{}', '{}', false, 'ES256', 'key', false, now(), '')",
                // One that is no point in the only way of writing, and one of another kind.
                "INSERT INTO client_secrets (tenant_id, id, client_id, key, created_at) \
                 VALUES ($1, gen_random_uuid(), 'digest', '{\"kty\":\"EC\",\"crv\":\"P-256\",\"x\":\"AA\",\"y\":\"AA\"}', now()), \
                        ($1, gen_random_uuid(), 'digest', '{\"kty\":\"RSA\",\"n\":\"AQAB\",\"e\":\"AQAB\"}', now())",
            ] {
                run(&db, t, sql, &[]).await;
            }
            let state = async || s.state(t).await.unwrap();
            let me = Origin::command();
            let to = || Holder::Program("digest".into());
            let fetch = async |reads| {
                let told = Told {
                    has: None,
                    mode: Mode::Idp,
                    tells_where: false,
                    reads,
                };
                match s.fetch((t, ISSUER), "notes", told).await.unwrap() {
                    Fetched::New(text) => text,
                    other => panic!("{other:?}"),
                }
            };
            let old = fetch(2).await;
            let early = s.change(t, &me, &give("reader", to(), None)).await;
            assert_eq!(kind(early), Some(Kind::Precondition));
            assert!(fetch(3).await.ends_with(
                r#""audience":"https://id.example.org/programs/notes","programs":{}}"#
            ));
            assert!(!state().await.program("digest").unwrap().proves_itself());

            // A key of its own, as pairing keeps it.
            let point = "A".repeat(43);
            let mut ear = db.listen("rights").await.unwrap();
            // The other tests ring the same bell.
            let mut rings = async || {
                let ours = async { while ear.next().await.unwrap() != t.0.to_string() {} };
                let heard = tokio::time::timeout(std::time::Duration::from_secs(5), ours).await;
                heard.expect("at once");
            };
            let new_key = "INSERT INTO client_secrets (tenant_id, id, client_id, key, created_at) \
                 VALUES ($1, $2, 'digest', '{\"kty\":\"EC\",\"crv\":\"P-256\",\"x\":\"' || repeat('A', 43) || \
                         '\",\"y\":\"' || repeat('A', 43) || '\"}', now())";
            let first = Uuid::now_v7();
            run(&db, t, new_key, &[first]).await;
            assert!(state().await.program("digest").unwrap().proves_itself());

            let until = now() + Duration::days(3);
            for until in [None, Some(until)] {
                let before = state().await.number;
                s.change(t, &me, &give("reader", to(), until)).await.unwrap();
                rings().await;
                assert_eq!(state().await.number, before + 1);
            }
            let given = state().await;
            let all = &given.programs.iter().find(|p| p.id == "notes").unwrap().grants;
            let holds: Vec<_> = all.iter().filter(|g| g.holds(now())).collect();
            assert_eq!((all.len(), holds.len()), (2, 1));
            assert_eq!((&holds[0].to, holds[0].used_at), (&to(), None));
            assert_eq!(holds[0].until.unwrap().unix_timestamp(), until.unix_timestamp());
            // Nobody else reads it as a role for everybody.
            assert_eq!(one::<i64>(&db, t, "SELECT count(*) FROM grants").await, 0);
            let nobody = "SELECT may_use(id, 'notes', gen_random_uuid()) FROM tenants WHERE name = 'a'";
            assert!(!one::<bool>(&db, t, nobody).await);

            let text = fetch(3).await;
            let part = format!(
                r#""programs":{{"digest":{{"name":"Digest","keys":[{{"crv":"P-256","kty":"EC","x":"{point}","y":"{point}"}}],"roles":[{{"id":"{}","role":"reader","until":{}}}]}}}}"#,
                holds[0].id,
                until.unix_timestamp()
            );
            assert!(text.contains(&part), "{part} in {text}");
            let same = old.replace(r#""version":1,"manifest""#, r#""version":2,"manifest""#);
            assert_eq!(fetch(2).await, same, "as before");
            fetch(3).await;

            // Another key rings and is no change of rights; that a role was used is
            // neither.
            let sql = "DELETE FROM client_secrets WHERE tenant_id = $1 AND id = $2";
            run(&db, t, sql, &[first]).await;
            rings().await;
            assert!(fetch(3).await.ends_with(r#""programs":{}}"#), "no key, no entry");
            run(&db, t, new_key, &[Uuid::now_v7()]).await;
            rings().await;
            assert!(fetch(3).await.contains(&part));
            s.used(t, "notes", &["digest", "nobody"]).await.unwrap();
            s.used(t, "digest", &["digest"]).await.unwrap();
            let after = state().await;
            assert_eq!(after.number, given.number);
            let used = |s: &State| {
                let p = s.programs.iter().find(|p| p.id == "notes").unwrap();
                p.grants.iter().map(|g| g.used_at.is_some()).collect::<Vec<_>>()
            };
            assert_eq!(used(&after), [false, true], "only the one that counts");

            // It goes with either program.
            run(&db, t, "DELETE FROM clients WHERE tenant_id = $1 AND id = 'digest'", &[]).await;
            rings().await;
            assert_eq!(one::<i64>(&db, t, "SELECT count(*) FROM program_grants").await, 0);
            assert!(fetch(3).await.ends_with(r#""programs":{}}"#));
        })
        .await;
    }

    /// T24: nothing of another tenant, by any method.
    #[tokio::test]
    async fn another_tenant() {
        testdb::with(async |db| {
            let s = service(&db);
            let (a, b) = (tenant(&db, "a").await, testdb::tenant(&db, "b").await);
            let ada = person(&db, a).await;
            let notes = json::read(NOTES.as_bytes()).unwrap();
            s.receive(a, ("notes", ""), &notes).await.unwrap();
            let role = give("admin", Holder::Person(ada), None);
            s.change(a, &Origin::command(), &role).await.unwrap();
            let before = s.state(a).await.unwrap();

            let empty = s.state(b).await.unwrap();
            assert_eq!((empty.people.len(), empty.programs.len()), (0, 0));
            let told = Told {
                has: None,
                mode: Mode::Idp,
                tells_where: false,
                reads: 1,
            };
            assert_eq!(
                kind(s.fetch((b, ISSUER), "notes", told).await),
                Some(Kind::NotFound)
            );
            assert_eq!(
                kind(s.receive(b, ("notes", ""), &notes).await),
                Some(Kind::NotFound)
            );
            let note = Origin::command().note(now(), "test", "client", "notes");
            let mut other = before.clone();
            other.programs[0].grants.clear();
            let saved = s.store.save(b, &other, &before, &note).await;
            assert_eq!(kind(saved), Some(Kind::NotFound));
            let ages = now() + Duration::days(9999);
            s.store
                .end_what_is_over(b, Time::UNIX_EPOCH, ages)
                .await
                .unwrap();
            assert_eq!(
                one::<i64>(&db, a, "SELECT count(*) FROM service_sessions").await,
                1
            );
            assert_eq!(s.state(a).await.unwrap(), before);
        })
        .await;
    }

    /// A database of the version before keeps its epoch: programs may know it.
    #[tokio::test]
    async fn the_migration() {
        testdb::empty(async |db| {
            db.migrate_to(12).await.unwrap();
            let sql = "INSERT INTO installation (proof) VALUES ('')";
            sqlx::query(sql).execute(db.no_tenant()).await.unwrap();
            let t = tenant(&db, "a").await;
            person(&db, t).await;
            db.migrate().await.unwrap();
            assert_eq!(
                one::<i64>(&db, t, "SELECT epoch FROM installation").await,
                1
            );
            assert_eq!(service(&db).state(t).await.unwrap().people.len(), 1);
        })
        .await;
    }
}
