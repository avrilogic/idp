//! What a program says can be done in it
//! (specs/004-permissions/contracts/manifest.schema.json).

use std::collections::{BTreeMap, BTreeSet};

pub use idp_rights::{Level, Proof};

use super::Node;

/// The format that is understood here.
const FORMAT: i64 = 1;
/// The largest number that every JSON library keeps.
const MAX_VERSION: i64 = (1 << 53) - 1;
const MAX_ACTIONS: usize = 300;
const MAX_ROLES: usize = 50;
const MAX_INCLUDES: usize = 10;
const MAX_NAME: usize = 40;
const MAX_TITLE: usize = 80;
const MAX_HELP: usize = 300;
/// More of them help nobody.
const MAX_MISTAKES: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    /// Which software it is. Which program it is at idp is told by its key.
    pub software: String,
    pub version: i64,
    pub title: String,
    /// In the order of the file, as everything here: it is the one in which
    /// people think of them.
    pub actions: Vec<Action>,
    pub roles: Vec<Role>,
    /// What an action was called before.
    pub renamed: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub title: String,
    pub help: Option<String>,
    pub level: Level,
    /// Never by a key, an agent or a program.
    pub person_only: bool,
    /// Who does it has to show again that it is them.
    pub proof: Option<Proof>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Role {
    pub name: String,
    pub title: String,
    pub help: Option<String>,
    pub includes: Vec<String>,
    pub actions: Vec<String>,
    /// Whoever may use the program has it.
    pub everyone: bool,
}

/// What is wrong, and where: `/roles/editor/actions/0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    pub at: String,
    pub says: String,
}

impl Manifest {
    /// Reads one. All mistakes at once, each with its place.
    pub fn read(node: &Node) -> Result<Manifest, Vec<Mistake>> {
        let mut r = Reader(vec![]);
        let manifest = r.manifest(node);
        r.check(&manifest);
        r.0.truncate(MAX_MISTAKES);
        if r.0.is_empty() {
            Ok(manifest)
        } else {
            Err(r.0)
        }
    }

    /// The same as it came in.
    pub fn to_node(&self) -> Node {
        let mut all = vec![
            ("manifest", Node::Number(FORMAT)),
            ("software", Node::text(&self.software)),
            ("version", Node::Number(self.version)),
            ("title", Node::text(&self.title)),
            (
                "actions",
                Node::map(self.actions.iter().map(|a| (&a.name, a.to_node()))),
            ),
            (
                "roles",
                Node::map(self.roles.iter().map(|r| (&r.name, r.to_node()))),
            ),
        ];
        if !self.renamed.is_empty() {
            let renamed = self.renamed.iter();
            let renamed = renamed.map(|(old, new)| (old, Node::text(new)));
            all.push(("renamed", Node::map(renamed)));
        }
        Node::map(all)
    }

    pub fn action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.name == name)
    }

    pub fn role(&self, name: &str) -> Option<&Role> {
        self.roles.iter().find(|r| r.name == name)
    }

    /// What each role contains, with what it includes.
    pub fn contents(&self) -> BTreeMap<String, BTreeSet<String>> {
        let all = self.roles.iter();
        all.map(|r| (r.name.clone(), self.content(r).0)).collect()
    }

    /// What a role contains, and whether it includes itself in the end.
    fn content(&self, role: &Role) -> (BTreeSet<String>, bool) {
        let (mut actions, mut seen) = (BTreeSet::new(), BTreeSet::new());
        let mut open = vec![role];
        let mut circle = false;
        while let Some(next) = open.pop() {
            actions.extend(next.actions.iter().cloned());
            for name in &next.includes {
                circle |= *name == role.name;
                if seen.insert(name) {
                    open.extend(self.role(name));
                }
            }
        }
        (actions, circle)
    }
}

impl Action {
    pub(super) fn to_node(&self) -> Node {
        let mut all = vec![("title", Node::text(&self.title))];
        all.extend(self.help.iter().map(|h| ("help", Node::text(h))));
        all.push(("level", Node::text(level_word(self.level))));
        if self.person_only {
            all.push(("person_only", Node::Bool(true)));
        }
        all.extend(self.proof.map(|p| ("proof", Node::text(proof_word(p)))));
        Node::map(all)
    }

    /// Reads one that idp wrote down itself.
    pub(super) fn kept(name: &str, node: &Node) -> Option<Action> {
        let mut r = Reader(vec![]);
        let action = r.action("", name, node);
        r.0.is_empty().then_some(action)
    }
}

impl Role {
    fn to_node(&self) -> Node {
        let mut all = vec![("title", Node::text(&self.title))];
        all.extend(self.help.iter().map(|h| ("help", Node::text(h))));
        if !self.includes.is_empty() {
            all.push(("includes", Node::texts(&self.includes)));
        }
        all.push(("actions", Node::texts(&self.actions)));
        if self.everyone {
            all.push(("everyone", Node::Bool(true)));
        }
        Node::map(all)
    }
}

pub(super) fn level_word(level: Level) -> &'static str {
    match level {
        Level::Read => "read",
        Level::Change => "change",
        Level::Manage => "manage",
    }
}

pub(super) fn proof_word(proof: Proof) -> &'static str {
    match proof {
        Proof::Again => "again",
        Proof::SecondFactor => "second_factor",
    }
}

/// a-z first, then also digits and _.
fn is_name(s: &str) -> bool {
    (1..=MAX_NAME).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `thing.verb`
fn is_action(s: &str) -> bool {
    s.split_once('.')
        .is_some_and(|(thing, verb)| is_name(thing) && is_name(verb))
}

/// Reads and remembers what is wrong. What cannot be read is left empty: with
/// a mistake, nothing of it counts.
struct Reader(Vec<Mistake>);

impl Reader {
    fn wrong(&mut self, at: &str, says: impl Into<String>) {
        if self.0.len() <= MAX_MISTAKES {
            let (at, says) = (at.to_owned(), says.into());
            self.0.push(Mistake { at, says });
        }
    }

    /// The entries of a map, each with its place. Names that are there twice or
    /// that do not fit are mistakes.
    fn entries<'n>(
        &mut self,
        at: &str,
        node: Option<&'n Node>,
        most: usize,
        (fits, wanted): (fn(&str) -> bool, &str),
    ) -> Vec<(String, &'n str, &'n Node)> {
        let all = match node {
            None => return vec![],
            Some(Node::Map(all)) => all,
            Some(_) => {
                self.wrong(at, "must be a map");
                return vec![];
            }
        };
        if all.len() > most {
            self.wrong(at, format!("at most {most}"));
            return vec![];
        }
        let mut seen = BTreeSet::new();
        let mut found = vec![];
        for (name, node) in all {
            let place = format!("{at}/{}", place(name));
            if !fits(name) {
                self.wrong(&place, wanted);
            } else if !seen.insert(name) {
                self.wrong(&place, "is there twice");
            } else {
                found.push((place, name.as_str(), node));
            }
        }
        found
    }

    /// Looks whether a map has these fields and no others.
    fn fields(&mut self, at: &str, node: &Node, needed: &[&str], more: &[&str]) {
        let Node::Map(all) = node else {
            return self.wrong(at, "must be a map");
        };
        let mut seen = BTreeSet::new();
        for (name, _) in all {
            let place = format!("{at}/{}", place(name));
            if !needed.contains(&name.as_str()) && !more.contains(&name.as_str()) {
                self.wrong(&place, "is not known");
            } else if !seen.insert(name.as_str()) {
                self.wrong(&place, "is there twice");
            }
        }
        for name in needed.iter().filter(|n| !seen.contains(**n)) {
            self.wrong(at, format!("{name} is missing"));
        }
    }

    fn text(&mut self, at: &str, node: Option<&Node>, most: usize) -> String {
        let Some(node) = node else {
            return String::new();
        };
        let text = node.as_text().unwrap_or_default();
        let odd = text.chars().any(char::is_control);
        if !(1..=most).contains(&text.chars().count()) || text.trim() != text || odd {
            let says = format!("must be a text of 1 to {most} characters in one line");
            self.wrong(at, says);
        }
        text.to_owned()
    }

    /// Only `true`: leaving it out says the other.
    fn only_true(&mut self, at: &str, node: Option<&Node>) -> bool {
        if node.is_some_and(|n| *n != Node::Bool(true)) {
            self.wrong(at, "must be true, or left out");
        }
        node.is_some()
    }

    /// A list of names, each once.
    fn names(&mut self, at: &str, node: Option<&Node>, most: usize) -> Vec<String> {
        let all = match node {
            None => return vec![],
            Some(Node::List(all)) if all.len() <= most => all,
            Some(_) => {
                self.wrong(at, format!("must be a list of at most {most} names"));
                return vec![];
            }
        };
        let mut found: Vec<String> = vec![];
        for (i, node) in all.iter().enumerate() {
            match node.as_text() {
                Some(name) if found.iter().any(|f| f == name) => {
                    self.wrong(&format!("{at}/{i}"), "is there twice");
                }
                Some(name) => found.push(name.to_owned()),
                None => self.wrong(&format!("{at}/{i}"), "must be a name"),
            }
        }
        found
    }

    fn manifest(&mut self, node: &Node) -> Manifest {
        let needed = [
            "manifest", "software", "version", "title", "actions", "roles",
        ];
        let format = node.get("manifest").and_then(Node::as_number);
        if format.is_some_and(|f| f != FORMAT) {
            // Whatever else is strange in it may be right there.
            self.wrong("/manifest", "this idp reads format 1 only");
        } else {
            if format.is_none() && node.get("manifest").is_some() {
                self.wrong("/manifest", "must be 1");
            }
            self.fields("", node, &needed, &["renamed", "things"]);
        }
        if node.get("things").is_some() {
            let says = "this idp gives roles for whole programs only; leave it out";
            self.wrong("/things", says);
        }
        let software = self.text("/software", node.get("software"), MAX_NAME);
        if !software.is_empty() && !is_name(&software) {
            self.wrong("/software", A_NAME.1);
        }
        let version = node.get("version").and_then(Node::as_number);
        if node.get("version").is_some() && !version.is_some_and(|v| (1..=MAX_VERSION).contains(&v))
        {
            self.wrong("/version", "must be a whole number from 1 on");
        }
        let actions = self.entries("/actions", node.get("actions"), MAX_ACTIONS, AN_ACTION);
        let actions = actions.into_iter();
        let actions: Vec<Action> = actions
            .map(|(at, name, n)| self.action(&at, name, n))
            .collect();
        let roles = self.entries("/roles", node.get("roles"), MAX_ROLES, A_NAME);
        let roles: Vec<Role> = roles
            .into_iter()
            .map(|(at, name, n)| self.role(&at, name, n))
            .collect();
        for (at, all) in [
            ("/actions", actions.is_empty()),
            ("/roles", roles.is_empty()),
        ] {
            if all && self.0.is_empty() {
                self.wrong(at, "at least one");
            }
        }
        let renamed = self.entries("/renamed", node.get("renamed"), MAX_ACTIONS, AN_ACTION);
        let renamed = renamed.into_iter().map(|(at, old, new)| {
            let new = new.as_text().unwrap_or_default();
            if !is_action(new) {
                self.wrong(&at, AN_ACTION.1);
            }
            (old.to_owned(), new.to_owned())
        });
        let renamed = renamed.collect();
        Manifest {
            software,
            version: version.unwrap_or_default(),
            title: self.text("/title", node.get("title"), MAX_TITLE),
            actions,
            roles,
            renamed,
        }
    }

    fn action(&mut self, at: &str, name: &str, node: &Node) -> Action {
        let more = ["help", "person_only", "proof", "on"];
        self.fields(at, node, &["title", "level"], &more);
        if node.get("on").is_some() {
            let says = "this idp gives roles for whole programs only; leave it out";
            self.wrong(&format!("{at}/on"), says);
        }
        let level = match node.get("level").and_then(Node::as_text) {
            Some("read") => Level::Read,
            Some("change") => Level::Change,
            Some("manage") => Level::Manage,
            _ => {
                if node.get("level").is_some() {
                    self.wrong(&format!("{at}/level"), "must be read, change or manage");
                }
                Level::Manage
            }
        };
        let proof = match node.get("proof").map(Node::as_text) {
            None => None,
            Some(Some("again")) => Some(Proof::Again),
            Some(Some("second_factor")) => Some(Proof::SecondFactor),
            Some(_) => {
                self.wrong(&format!("{at}/proof"), "must be again or second_factor");
                None
            }
        };
        let help = node.get("help");
        Action {
            name: name.to_owned(),
            title: self.text(&format!("{at}/title"), node.get("title"), MAX_TITLE),
            help: help.map(|h| self.text(&format!("{at}/help"), Some(h), MAX_HELP)),
            level,
            person_only: self.only_true(&format!("{at}/person_only"), node.get("person_only")),
            proof,
        }
    }

    fn role(&mut self, at: &str, name: &str, node: &Node) -> Role {
        let more = ["help", "includes", "everyone"];
        self.fields(at, node, &["title", "actions"], &more);
        let help = node.get("help");
        let includes = format!("{at}/includes");
        Role {
            name: name.to_owned(),
            title: self.text(&format!("{at}/title"), node.get("title"), MAX_TITLE),
            help: help.map(|h| self.text(&format!("{at}/help"), Some(h), MAX_HELP)),
            includes: self.names(&includes, node.get("includes"), MAX_INCLUDES),
            actions: self.names(&format!("{at}/actions"), node.get("actions"), MAX_ACTIONS),
            everyone: self.only_true(&format!("{at}/everyone"), node.get("everyone")),
        }
    }

    /// What one part says about another.
    fn check(&mut self, m: &Manifest) {
        let mut titles = BTreeSet::new();
        for role in &m.roles {
            let at = format!("/roles/{}", role.name);
            for (i, name) in role.includes.iter().enumerate() {
                if m.role(name).is_none() {
                    let says = format!("there is no role {}", place(name));
                    self.wrong(&format!("{at}/includes/{i}"), says);
                }
            }
            for (i, name) in role.actions.iter().enumerate() {
                // Without any, that is what is wrong.
                if m.action(name).is_none() && !m.actions.is_empty() {
                    let says = format!("there is no action {}", place(name));
                    self.wrong(&format!("{at}/actions/{i}"), says);
                }
            }
            // People choose by the title.
            if !titles.insert(role.title.to_lowercase()) && !role.title.is_empty() {
                self.wrong(&format!("{at}/title"), "another role is called the same");
            }
            let (content, circle) = m.content(role);
            if circle {
                self.wrong(&format!("{at}/includes"), "includes itself in the end");
            }
            if role.everyone {
                let strict = |a: &Action| a.person_only || a.proof.is_some();
                let too_much = |a: &&Action| a.level == Level::Manage || strict(a);
                let content = content.iter().filter_map(|name| m.action(name));
                for a in content.filter(too_much) {
                    let what = &a.name;
                    let says = format!("{what} is too much for everyone who may use the program");
                    self.wrong(&format!("{at}/everyone"), says);
                }
            }
        }
        for (old, new) in &m.renamed {
            let at = format!("/renamed/{old}");
            if m.action(old).is_some() {
                self.wrong(&at, "this action still exists");
            }
            if is_action(new) && m.action(new).is_none() {
                self.wrong(&at, format!("there is no action {new}"));
            }
        }
    }
}

const A_NAME: (fn(&str) -> bool, &str) = (
    is_name,
    "a name has 1 to 40 characters out of a-z, 0-9 and _, and begins with a letter",
);
const AN_ACTION: (fn(&str) -> bool, &str) = (
    is_action,
    "an action is called thing.verb, each out of a-z, 0-9 and _",
);

/// A name as a place shows it. It comes from outside, so it can be anything.
fn place(name: &str) -> String {
    let plain = |c: char| if c.is_control() || c == '/' { '?' } else { c };
    name.chars().take(2 * MAX_NAME + 1).map(plain).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn action(title: &str, level: Level) -> Node {
        let level = Node::text(level_word(level));
        Node::map([("title", Node::text(title)), ("level", level)])
    }

    fn role(title: &str, more: Vec<(&str, Node)>) -> Node {
        Node::map([("title", Node::text(title))].into_iter().chain(more))
    }

    /// Field Notes: readers, editors, administrators.
    pub fn field_notes() -> Node {
        let actions = Node::map([
            ("page.read", action("Read pages", Level::Read)),
            ("page.edit", action("Write pages", Level::Change)),
            ("people.manage", action("Manage people", Level::Manage)),
        ]);
        let roles = Node::map([
            (
                "reader",
                role(
                    "Reader",
                    vec![
                        ("actions", Node::texts(["page.read"])),
                        ("everyone", Node::Bool(true)),
                    ],
                ),
            ),
            (
                "editor",
                role(
                    "Editor",
                    vec![
                        ("includes", Node::texts(["reader"])),
                        ("actions", Node::texts(["page.edit"])),
                    ],
                ),
            ),
            (
                "admin",
                role(
                    "Administrator",
                    vec![
                        ("includes", Node::texts(["editor"])),
                        ("actions", Node::texts(["people.manage"])),
                    ],
                ),
            ),
        ]);
        Node::map([
            ("manifest", Node::Number(1)),
            ("software", Node::text("field_notes")),
            ("version", Node::Number(1)),
            ("title", Node::text("Field Notes")),
            ("actions", actions),
            ("roles", roles),
        ])
    }

    /// Sets what stands at a place, or takes it away.
    pub fn set(node: &mut Node, at: &str, to: Option<Node>) {
        let (first, rest) = at[1..].split_once('/').unwrap_or((&at[1..], ""));
        let Node::Map(all) = node else { panic!("{at}") };
        if rest.is_empty() {
            all.retain(|(name, _)| name != first);
            all.extend(to.map(|to| (first.to_owned(), to)));
        } else {
            let found = all.iter_mut().find(|(name, _)| name == first);
            set(&mut found.unwrap().1, &format!("/{rest}"), to);
        }
    }

    #[test]
    fn what_is_read_is_written() {
        let node = field_notes();
        let m = Manifest::read(&node).unwrap();
        assert_eq!(m.to_node(), node);
        assert_eq!(m.contents()["admin"].len(), 3);
        assert_eq!(m.contents()["editor"].len(), 2);
    }

    /// FR-301: one file for each rule.
    #[test]
    fn broken_files() {
        let long = |n: usize| Node::text("x".repeat(n));
        let list = |all: &[&str]| Node::texts(all.iter().copied());
        for (at, to, place, says) in [
            ("/manifest", Some(Node::Number(2)), "/manifest", "format 1"),
            ("/manifest", None, "", "manifest is missing"),
            ("/title", None, "", "title is missing"),
            ("/title", Some(long(81)), "/title", "1 to 80"),
            ("/title", Some(Node::text("a\nb")), "/title", "one line"),
            ("/title", Some(Node::text(" a")), "/title", "one line"),
            (
                "/software",
                Some(Node::text("Field Notes")),
                "/software",
                "a-z",
            ),
            ("/version", Some(Node::Number(0)), "/version", "from 1"),
            ("/version", Some(Node::Odd), "/version", "whole number"),
            ("/version", Some(Node::Number(1 << 53)), "/version", "whole"),
            (
                "/things",
                Some(Node::map([("a", Node::Null)])),
                "/things",
                "whole programs",
            ),
            ("/colour", Some(Node::Null), "/colour", "not known"),
            ("/actions", Some(Node::List(vec![])), "/actions", "a map"),
            ("/roles", Some(Node::Map(vec![])), "/roles", "at least one"),
            (
                "/actions/Page",
                Some(Node::Null),
                "/actions/Page",
                "thing.verb",
            ),
            (
                "/actions/page.read/level",
                None,
                "/actions/page.read",
                "level is missing",
            ),
            (
                "/actions/page.read/level",
                Some(Node::text("look")),
                "/actions/page.read/level",
                "read, change",
            ),
            (
                "/actions/page.read/person_onyl",
                Some(Node::Bool(true)),
                "/actions/page.read/person_onyl",
                "not known",
            ),
            (
                "/actions/page.read/person_only",
                Some(Node::Bool(false)),
                "/actions/page.read/person_only",
                "left out",
            ),
            (
                "/actions/page.read/proof",
                Some(Node::text("passkey")),
                "/actions/page.read/proof",
                "again or second_factor",
            ),
            (
                "/actions/page.read/on",
                Some(list(&["page"])),
                "/actions/page.read/on",
                "whole programs",
            ),
            (
                "/actions/page.read/help",
                Some(long(301)),
                "/actions/page.read/help",
                "300",
            ),
            (
                "/roles/editor/actions",
                Some(list(&["page.edt"])),
                "/roles/editor/actions/0",
                "no action page.edt",
            ),
            (
                "/roles/editor/actions",
                Some(list(&["page.edit", "page.edit"])),
                "/roles/editor/actions/1",
                "twice",
            ),
            (
                "/roles/editor/includes",
                Some(list(&["readr"])),
                "/roles/editor/includes/0",
                "no role readr",
            ),
            (
                "/roles/reader/includes",
                Some(list(&["admin"])),
                "/roles/reader/includes",
                "itself",
            ),
            (
                "/roles/reader/title",
                Some(Node::text("editor")),
                "/roles/editor/title",
                "the same",
            ),
            // Not in the role itself, but in one that it includes.
            (
                "/roles/admin/everyone",
                Some(Node::Bool(true)),
                "/roles/admin/everyone",
                "people.manage is too much",
            ),
            (
                "/actions/page.read/person_only",
                Some(Node::Bool(true)),
                "/roles/reader/everyone",
                "page.read is too much",
            ),
            (
                "/renamed",
                Some(Node::map([("page.write", Node::text("page.edt"))])),
                "/renamed/page.write",
                "no action page.edt",
            ),
            (
                "/renamed",
                Some(Node::map([("page.read", Node::text("page.edit"))])),
                "/renamed/page.read",
                "still exists",
            ),
        ] {
            let mut node = field_notes();
            set(&mut node, at, to.clone());
            let mistakes = Manifest::read(&node).unwrap_err();
            let fits = |m: &Mistake| m.at == place && m.says.contains(says);
            assert!(mistakes.iter().any(fits), "{at} {to:?}: {mistakes:?}");
        }
        // Twice the same name, which a map of Rust would hide.
        let mut node = field_notes();
        if let Node::Map(all) = &mut node {
            all.push(("version".into(), Node::Number(9)));
        }
        assert_eq!(Manifest::read(&node).unwrap_err()[0].at, "/version");
        // All at once, but not without end.
        let mut node = field_notes();
        let wrong = (0..200).map(|i| (format!("a.b{i}"), Node::Null));
        set(&mut node, "/actions", Some(Node::map(wrong)));
        assert_eq!(Manifest::read(&node).unwrap_err().len(), MAX_MISTAKES);
        assert!(Manifest::read(&Node::Null).is_err());
    }
}
