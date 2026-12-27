//! What idp knows about what can be done in a program: the manifest that
//! counts, the one that waits, and what a version before could do.

use std::collections::{BTreeMap, BTreeSet};

use super::manifest::{Action, Manifest, Mistake};
use super::{Level, Node};
use crate::kernel::{Duration, Time};

/// So long an action that is gone from the manifest still works, for an older
/// image that comes back.
pub const RETIRED_LENGTH: Duration = Duration::days(90);

/// The catalogue of one program. It changes through its methods only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalogue {
    accepted: Option<Manifest>,
    waiting: Option<Waiting>,
    retired: Vec<Retired>,
    failed: Option<Failed>,
    /// The version with which each action of the accepted manifest came.
    came: BTreeMap<String, i64>,
}

/// A manifest by which somebody would get more.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub manifest: Manifest,
    pub since: Time,
    /// An administrator has seen it and said: not now.
    pub put_off: bool,
}

/// An action that the manifest names no more.
#[derive(Clone, Debug, PartialEq)]
pub struct Retired {
    pub action: Action,
    /// The roles that had it.
    pub roles: Vec<String>,
    pub since: Time,
}

/// The last manifest that was refused, if none has counted since.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub at: Time,
    pub mistakes: Vec<Mistake>,
}

/// What a manifest is, compared with what is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Compared {
    /// It counts already.
    Counts,
    /// It waits already.
    Waits,
    /// Lower than the one that counts.
    Older,
    /// It has to be weighed.
    New,
    /// The same version said something else before.
    OtherContent,
    /// The key belongs to a program that runs other software.
    OtherSoftware,
}

impl Catalogue {
    pub fn accepted(&self) -> Option<&Manifest> {
        self.accepted.as_ref()
    }

    pub fn waiting(&self) -> Option<&Waiting> {
        self.waiting.as_ref()
    }

    pub fn failed(&self) -> Option<&Failed> {
        self.failed.as_ref()
    }

    /// Actions that are gone from the manifest, but not yet for good.
    pub fn retired(&self, now: Time) -> impl Iterator<Item = &Retired> {
        let all = self.retired.iter();
        all.filter(move |r| now < r.since + RETIRED_LENGTH)
    }

    /// Everything that can be done.
    pub fn actions(&self, now: Time) -> impl Iterator<Item = &Action> {
        let accepted = self.accepted.iter().flat_map(|m| &m.actions);
        accepted.chain(self.retired(now).map(|r| &r.action))
    }

    pub fn action(&self, name: &str, now: Time) -> Option<&Action> {
        self.actions(now).find(|a| a.name == name)
    }

    /// What gets another name by a manifest, old and new: only what is really
    /// called so until now. A manifest names it for a long time; only the first
    /// one counts, or what somebody took away since then would come back.
    pub(super) fn renamed<'a>(
        &self,
        new: &'a Manifest,
        now: Time,
    ) -> impl Iterator<Item = &'a (String, String)> {
        let known = self.accepted().map_or(&[][..], |m| &m.renamed);
        let was = move |pair: &&(String, String)| {
            self.action(&pair.0, now).is_some() && !known.contains(pair)
        };
        new.renamed.iter().filter(was)
    }

    /// The version with which an action came. Whoever chose actions for a role
    /// of their own before has not seen it.
    pub fn came(&self, action: &str) -> Option<i64> {
        self.came.get(action).copied()
    }

    /// What the program's roles contain.
    pub fn roles(&self, now: Time) -> BTreeMap<String, BTreeSet<String>> {
        let accepted = self.accepted.as_ref();
        let mut roles = accepted.map(Manifest::contents).unwrap_or_default();
        for r in self.retired(now) {
            for name in &r.roles {
                // A role that is gone gives nothing, whatever it had.
                if let Some(role) = roles.get_mut(name) {
                    role.insert(r.action.name.clone());
                }
            }
        }
        roles
    }

    pub(super) fn compare(&self, new: &Manifest) -> Compared {
        let counts = self.accepted.as_ref();
        let waits = self.waiting.as_ref().map(|w| &w.manifest);
        if counts.is_some_and(|c| c.software != new.software) {
            return Compared::OtherSoftware;
        }
        for (there, same) in [(counts, Compared::Counts), (waits, Compared::Waits)] {
            if let Some(there) = there.filter(|m| m.version == new.version) {
                return if there == new {
                    same
                } else {
                    Compared::OtherContent
                };
            }
        }
        match counts {
            Some(c) if new.version < c.version => Compared::Older,
            _ => Compared::New,
        }
    }

    /// Lets a manifest count.
    pub(super) fn accept(&mut self, new: Manifest, now: Time) {
        let roles = self.roles(now);
        let gone = |a: &&Action| new.action(&a.name).is_none();
        let gone: Vec<Action> = self.actions(now).filter(gone).cloned().collect();
        let since = |name: &str| {
            let before = self.retired.iter().find(|r| r.action.name == name);
            before.map_or(now, |r| r.since)
        };
        let retired = gone.into_iter().map(|action| {
            let had = roles.iter().filter(|(_, all)| all.contains(&action.name));
            Retired {
                roles: had.map(|(role, _)| role.clone()).collect(),
                since: since(&action.name),
                action,
            }
        });
        self.retired = retired.collect();
        let came = new.actions.iter().map(|a| {
            // Under its old name it was there already.
            let old = new.renamed.iter().find(|(_, to)| *to == a.name);
            let names = [Some(&a.name), old.map(|(from, _)| from)];
            let before = names.iter().flatten().find_map(|n| self.came.get(*n));
            (a.name.clone(), before.copied().unwrap_or(new.version))
        });
        self.came = came.collect();
        self.accepted = Some(new);
        self.waiting = None;
        self.failed = None;
    }

    pub(super) fn wait(&mut self, manifest: Manifest, since: Time) {
        self.waiting = Some(Waiting {
            manifest,
            since,
            put_off: false,
        });
        self.failed = None;
    }

    /// Not now. False if it was said already, or nothing waits.
    pub(super) fn put_off(&mut self) -> bool {
        let Some(w) = self.waiting.as_mut().filter(|w| !w.put_off) else {
            return false;
        };
        w.put_off = true;
        true
    }

    /// Remembers what is wrong. False if it is known: a program that starts
    /// again and again says the same.
    pub(super) fn fail(&mut self, mistakes: Vec<Mistake>, at: Time) -> bool {
        if self.failed.as_ref().is_some_and(|f| f.mistakes == mistakes) {
            return false;
        }
        self.failed = Some(Failed { at, mistakes });
        true
    }

    /// For stores.
    pub fn to_node(&self) -> Node {
        let mut all = vec![];
        if let Some(m) = &self.accepted {
            all.push(("accepted", m.to_node()));
        }
        if let Some(w) = &self.waiting {
            let waiting = [
                ("manifest", w.manifest.to_node()),
                ("since", seconds(w.since)),
                ("put_off", Node::Bool(w.put_off)),
            ];
            all.push(("waiting", Node::map(waiting)));
        }
        let retired = self.retired.iter().map(|r| {
            Node::map([
                ("name", Node::text(&r.action.name)),
                ("action", r.action.to_node()),
                ("roles", Node::texts(&r.roles)),
                ("since", seconds(r.since)),
            ])
        });
        all.push(("retired", Node::List(retired.collect())));
        let came = self.came.iter().map(|(name, v)| (name, Node::Number(*v)));
        all.push(("came", Node::map(came)));
        if let Some(f) = &self.failed {
            let mistakes = f.mistakes.iter();
            let mistakes = mistakes.map(|m| Node::texts([&m.at, &m.says]));
            let failed = [
                ("at", seconds(f.at)),
                ("mistakes", Node::List(mistakes.collect())),
            ];
            all.push(("failed", Node::map(failed)));
        }
        Node::map(all)
    }

    /// For stores. None: that was not written by `to_node`.
    pub fn restore(node: &Node) -> Option<Catalogue> {
        let time = |n: &Node, name: &str| {
            let seconds = n.get(name).and_then(Node::as_number)?;
            Time::from_unix_timestamp(seconds).ok()
        };
        let texts = |n: &Node| -> Vec<String> {
            let all = n.as_list().iter().filter_map(Node::as_text);
            all.map(str::to_owned).collect()
        };
        let accepted = match node.get("accepted") {
            Some(m) => Some(Manifest::read(m).ok()?),
            None => None,
        };
        let waiting = match node.get("waiting") {
            Some(w) => Some(Waiting {
                manifest: Manifest::read(w.get("manifest")?).ok()?,
                since: time(w, "since")?,
                put_off: w.get("put_off") == Some(&Node::Bool(true)),
            }),
            None => None,
        };
        let retired = node.get("retired")?.as_list().iter().map(|r| {
            Some(Retired {
                action: Action::kept(r.get("name")?.as_text()?, r.get("action")?)?,
                roles: texts(r.get("roles")?),
                since: time(r, "since")?,
            })
        });
        let failed = match node.get("failed") {
            Some(f) => Some(Failed {
                at: time(f, "at")?,
                mistakes: f
                    .get("mistakes")?
                    .as_list()
                    .iter()
                    .map(|m| {
                        let [at, says] = <[String; 2]>::try_from(texts(m)).ok()?;
                        Some(Mistake { at, says })
                    })
                    .collect::<Option<_>>()?,
            }),
            None => None,
        };
        let came = node.get("came")?.as_map().iter();
        let came = came.map(|(name, v)| Some((name.clone(), v.as_number()?)));
        Some(Catalogue {
            accepted,
            waiting,
            retired: retired.collect::<Option<_>>()?,
            failed,
            came: came.collect::<Option<_>>()?,
        })
    }

    /// Whether the actions of a list contain one that manages.
    pub fn manages<'a>(&self, actions: impl IntoIterator<Item = &'a String>, now: Time) -> bool {
        let mut levels = actions.into_iter().filter_map(|a| self.action(a, now));
        levels.any(|a| a.level == Level::Manage)
    }
}

fn seconds(t: Time) -> Node {
    Node::Number(t.unix_timestamp())
}

#[cfg(test)]
mod tests {
    use super::super::manifest::tests::{field_notes, set};
    use super::*;

    fn at(days: i64) -> Time {
        Time::UNIX_EPOCH + Duration::days(days)
    }

    fn version(n: i64, change: impl FnOnce(&mut Node)) -> Manifest {
        let mut node = field_notes();
        set(&mut node, "/version", Some(Node::Number(n)));
        change(&mut node);
        Manifest::read(&node).unwrap()
    }

    #[test]
    fn what_a_manifest_is() {
        let mut c = Catalogue::default();
        assert_eq!(c.compare(&version(3, |_| ())), Compared::New);
        c.accept(version(3, |_| ()), at(0));
        c.wait(version(5, |_| ()), at(1));
        let title = |n: &mut Node| set(n, "/title", Some(Node::text("Notes")));
        let other = |n: &mut Node| set(n, "/software", Some(Node::text("wiki")));
        for (m, expected) in [
            (version(3, |_| ()), Compared::Counts),
            (version(3, title), Compared::OtherContent),
            (version(5, |_| ()), Compared::Waits),
            (version(5, title), Compared::OtherContent),
            (version(2, title), Compared::Older),
            (version(4, title), Compared::New),
            (version(6, |_| ()), Compared::New),
            (version(6, other), Compared::OtherSoftware),
        ] {
            assert_eq!(c.compare(&m), expected, "{} {}", m.version, m.software);
        }
    }

    /// US4.4, FR-304: an older image goes on working for 90 days.
    #[test]
    fn an_action_that_is_gone() {
        let mut c = Catalogue::default();
        c.accept(version(1, |_| ()), at(0));
        let without = |n: &mut Node| {
            set(n, "/actions/page.edit", None);
            set(n, "/roles/editor/actions", Some(Node::List(vec![])));
        };
        c.accept(version(2, without), at(10));
        c.accept(version(3, without), at(20));
        let can = |c: &Catalogue, now| {
            let role = &c.roles(now)["admin"];
            role.contains("page.edit") && c.action("page.edit", now).is_some()
        };
        assert!(can(&c, at(99)));
        assert!(!can(&c, at(100)), "since version 2, not since 3");
        assert_eq!(Catalogue::restore(&c.to_node()), Some(c.clone()));

        // It comes back, and in one role only: that is a decision.
        let back = |n: &mut Node| set(n, "/roles/admin/includes", Some(Node::texts(["reader"])));
        c.accept(version(4, back), at(30));
        assert!(!can(&c, at(31)));
        assert_eq!(c.retired(at(31)).count(), 0);

        // A role that is gone gives nothing.
        c.accept(version(5, |n| set(n, "/roles/admin", None)), at(40));
        assert!(!c.roles(at(40)).contains_key("admin"));
    }

    /// US7.2: a role of one's own does not grow, and its page counts these.
    #[test]
    fn when_an_action_came() {
        let mut c = Catalogue::default();
        c.accept(version(1, |_| ()), at(0));
        c.accept(
            version(2, |n| {
                let print = Node::map([
                    ("title", Node::text("Print a page")),
                    ("level", Node::text("read")),
                ]);
                set(n, "/actions/page.print", Some(print));
            }),
            at(1),
        );
        let came = ["page.edit", "page.print", "page.burn"].map(|a| c.came(a));
        assert_eq!(came, [Some(1), Some(2), None]);
    }

    #[test]
    fn what_is_kept() {
        let mut c = Catalogue::default();
        c.accept(version(1, |_| ()), at(0));
        c.wait(version(2, |_| ()), at(1));
        assert!(c.put_off());
        assert!(!c.put_off());
        let mistake = Mistake {
            at: "/title".into(),
            says: "\"no\"".into(),
        };
        assert!(c.fail(vec![mistake.clone()], at(2)));
        assert!(!c.fail(vec![mistake], at(3)));
        assert_eq!(Catalogue::restore(&c.to_node()), Some(c));
        assert_eq!(Catalogue::restore(&Node::Null), None);
    }
}
