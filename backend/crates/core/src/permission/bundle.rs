//! The rights of one program as it gets them
//! (specs/004-permissions/contracts/http.md). The spelling is fixed: the same
//! rights are the same text, and by that idp sees whether there is something
//! new.

use idp_rights::{Condition, Factor, Level, Rights, What, Whom};

use super::Node;
use super::manifest::{level_word, proof_word};
use super::state::{At, Key, Program, PublicKey, State};
use crate::kernel::Time;

/// With the programs that have a role of their own
/// (specs/016-service-identity/contracts/http.md): the newest format.
pub const WITH_PROGRAMS: i64 = 3;
/// With the keys of people (specs/006-machines-and-agents/contracts/http.md).
pub const WITH_KEYS: i64 = 2;
/// Without both, for programs that know no other.
pub const FIRST_FORMAT: i64 = 1;

/// Everything but where it stands in time.
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    program: String,
    manifest: i64,
    help: Vec<String>,
    rights: Rights,
    /// By id.
    keys: Vec<(String, Node)>,
    programs: Vec<(String, Node)>,
}

impl Bundle {
    /// None: the program has no manifest that counts.
    pub fn of(state: &State, p: &Program, now: Time) -> Option<Bundle> {
        let admins = state.people.iter().filter(|p| p.admin && p.open);
        let mut help: Vec<String> = admins.map(|p| p.name.clone()).collect();
        help.sort();
        let manifest = p.catalogue.accepted()?.version;
        let rights = state.rights(p, now);
        // Whoever may not use the program has no key there either.
        let theirs = |k: &&Key| rights.people.contains_key(&k.owner.to_string());
        let keys = state.keys.iter().filter(theirs);
        let mut keys: Vec<_> = keys
            .filter_map(|k| Some((k.id.simple().to_string(), key(k, p, now)?)))
            .collect();
        keys.sort_by(|a, b| a.0.cmp(&b.0));
        let programs = state.programs_in(p, now).into_iter();
        let programs = programs.filter_map(|(id, grants)| {
            let that = state.program(&id).ok()?;
            Some((id, other(that, &grants)?))
        });
        Some(Bundle {
            programs: programs.collect(),
            program: p.id.clone(),
            manifest,
            help,
            rights,
            keys,
        })
    }

    /// The text for a program that understands this format, or the newest one.
    /// `issuer` is where idp is; with it other programs name this one.
    pub fn text(&self, at: At, reads: i64, issuer: &str) -> String {
        let audience = format!("{issuer}/programs/{}", self.program);
        let format = reads.min(WITH_PROGRAMS);
        self.node(Some((at, &audience)), format).to_string()
    }

    /// The same for the same rights, whenever it is made and whoever asks: two
    /// copies of a program that understand different formats count one version.
    /// It is that of the lowest format that says everything, so that nothing seems
    /// new where nothing is.
    pub fn content(&self) -> String {
        let format = match (self.keys.is_empty(), self.programs.is_empty()) {
            (_, false) => WITH_PROGRAMS,
            (false, true) => WITH_KEYS,
            (true, true) => FIRST_FORMAT,
        };
        self.node(None, format).to_string()
    }

    /// Without `at` it is what is compared. The audience is not: it changes only
    /// with the address of idp, and then programs are connected anew.
    fn node(&self, at: Option<(At, &str)>, format: i64) -> Node {
        let r = &self.rights;
        let mut all = vec![
            ("format", Node::Number(format)),
            ("program", Node::text(&self.program)),
        ];
        if let Some((at, _)) = at {
            all.push(("epoch", Node::Number(at.epoch)));
            all.push(("version", Node::Number(at.version)));
        }
        let fresh = [("manage", r.fresh.manage), ("other", r.fresh.other)];
        let fresh = fresh.map(|(name, n)| (name, Node::Number(n)));
        let actions = r.actions.iter().map(|(name, a)| (name, action(a)));
        let things = r.things.iter().map(|(name, up)| (name, Node::texts(up)));
        let roles = r.roles.iter().map(|(name, all)| (name, Node::texts(all)));
        let people = r.people.iter().map(|(sub, grants)| {
            let grants = grants.iter().map(grant).collect();
            (sub, Node::List(grants))
        });
        all.extend([
            ("manifest", Node::Number(self.manifest)),
            ("fresh", Node::map(fresh)),
            ("help", Node::texts(&self.help)),
            ("actions", Node::map(actions)),
            ("things", Node::map(things)),
            ("roles", Node::map(roles)),
            ("everyone", Node::texts(&r.everyone)),
            ("people", Node::map(people)),
            ("rules", Node::List(r.rules.iter().map(rule).collect())),
        ]);
        if format >= WITH_KEYS {
            all.push(("keys", Node::map(self.keys.iter().cloned())));
        }
        if format >= WITH_PROGRAMS {
            all.extend(at.map(|(_, audience)| ("audience", Node::text(audience))));
            all.push(("programs", Node::map(self.programs.iter().cloned())));
        }
        Node::map(all)
    }
}

/// Another program that has a role here. None: it has no key to prove itself with.
fn other(p: &Program, grants: &[idp_rights::Grant]) -> Option<Node> {
    let mut keys: Vec<&PublicKey> = p.proves_with.iter().collect();
    keys.sort();
    let keys: Vec<Node> = keys
        .into_iter()
        .map(|k| {
            Node::map([
                ("crv", Node::text("P-256")),
                ("kty", Node::text("EC")),
                ("x", Node::text(&k.x)),
                ("y", Node::text(&k.y)),
            ])
        })
        .collect();
    (!keys.is_empty()).then(|| {
        Node::map([
            ("name", Node::text(&p.name)),
            ("keys", Node::List(keys)),
            ("roles", Node::List(grants.iter().map(grant).collect())),
        ])
    })
}

/// A key as a program checks it. None: it does not work there now.
fn key(k: &Key, p: &Program, now: Time) -> Option<Node> {
    let live = |until: &Option<Time>| until.is_none_or(|end| now < end);
    let secrets = k.secrets.iter().filter(|(_, until)| live(until));
    let secrets: Vec<Node> = secrets
        .map(|(hash, until)| {
            let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            let until = until.map(|end| ("until", Node::Number(end.unix_timestamp())));
            Node::map([("hash", Node::text(hash))].into_iter().chain(until))
        })
        .collect();
    if !k.holds(now) || secrets.is_empty() {
        return None;
    }
    let until = k
        .until
        .map(|end| ("until", Node::Number(end.unix_timestamp())));
    let what = [
        ("sub", Node::text(k.owner.to_string())),
        ("name", Node::text(&k.name)),
        ("agent", Node::Bool(k.agent)),
    ];
    let rest = [
        ("actions", Node::texts(k.actions(p, now)?)),
        ("secrets", Node::List(secrets)),
    ];
    Some(Node::map(what.into_iter().chain(until).chain(rest)))
}

fn action(a: &idp_rights::Action) -> Node {
    let mut all = vec![("level", Node::text(level_word(a.level)))];
    if !a.on.is_empty() {
        all.push(("on", Node::texts(&a.on)));
    }
    all.extend(a.proof.map(|p| ("proof", Node::text(proof_word(p)))));
    if a.person_only {
        all.push(("person_only", Node::Bool(true)));
    }
    Node::map(all)
}

fn grant(g: &idp_rights::Grant) -> Node {
    let mut all = vec![("id", Node::text(&g.id)), ("role", Node::text(&g.role))];
    all.extend(g.until.map(|end| ("until", Node::Number(end))));
    all.extend(g.on.as_ref().map(|t| {
        let thing = [("kind", Node::text(&t.kind)), ("id", Node::text(&t.id))];
        ("on", Node::map(thing))
    }));
    Node::map(all)
}

fn rule(r: &idp_rights::Rule) -> Node {
    let who = match &r.who {
        Whom::Everybody => Node::text("everybody"),
        Whom::Keys => Node::text("keys"),
        Whom::People(people) => Node::map([("people", Node::texts(people))]),
    };
    let what = match &r.what {
        // Everything reads at least.
        What::Everything | What::From(Level::Read) => ("everything", Node::Bool(true)),
        What::From(level) => ("level", Node::text(level_word(*level))),
        What::Actions(actions) => ("actions", Node::texts(actions)),
    };
    let unless = r.unless.iter().map(|c| {
        Node::map([match c {
            Condition::Network(all) => {
                let all = all.iter().map(ToString::to_string);
                ("network", Node::texts(all))
            }
            Condition::With(factor) => {
                let word = match factor {
                    Factor::Password => "password",
                    Factor::SecondFactor => "second_factor",
                    Factor::Passkey => "passkey",
                };
                ("signed_in_with", Node::text(word))
            }
            Condition::Within(seconds) => ("signed_in_within", Node::Number(*seconds)),
        }])
    });
    Node::map([
        ("id", Node::text(&r.id)),
        ("who", who),
        ("what", Node::map([what])),
        ("unless", Node::List(unless.collect())),
    ])
}
