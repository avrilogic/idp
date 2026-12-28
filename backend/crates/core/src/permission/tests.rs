//! The rules of the module, without a database: who gains by which change.

use std::collections::{BTreeMap, BTreeSet};

use super::manifest::tests::{field_notes, set};
use super::state::Stamp;
use super::weigh::weigh;
use super::*;

mod programs;

const ADA: Uuid = Uuid::from_u128(1);
const BOB: Uuid = Uuid::from_u128(2);
const CLEO: Uuid = Uuid::from_u128(3);
const DAN: Uuid = Uuid::from_u128(4);
const FAMILY: Uuid = Uuid::from_u128(10);
const WORK: Uuid = Uuid::from_u128(11);
const ISSUER: &str = "https://id.example.org";

fn at(days: i64) -> Time {
    Time::from_unix_timestamp(1_800_000_000).unwrap() + Duration::days(days)
}

fn manifest(version: i64, change: impl FnOnce(&mut Node)) -> Manifest {
    let mut node = field_notes();
    set(&mut node, "/version", Some(Node::Number(version)));
    change(&mut node);
    Manifest::read(&node).unwrap_or_else(|e| panic!("{e:?}"))
}

/// Ada administers, Bob and Cleo are family, and Field Notes is a program that
/// Bob and Cleo may use.
fn world() -> State {
    let person = |id, name: &str| Person {
        id,
        name: name.into(),
        open: true,
        admin: id == ADA,
    };
    let mut notes = Program {
        id: "notes".into(),
        name: "Field Notes".into(),
        ..Program::default()
    };
    notes.access.groups.insert(FAMILY);
    notes.catalogue.accept(manifest(1, |_| ()), at(-100));
    State {
        number: 1,
        people: vec![
            person(ADA, "Ada"),
            person(BOB, "Bob"),
            person(CLEO, "Cleo"),
            person(DAN, "Dan"),
        ],
        invited: vec![],
        groups: vec![
            Group {
                id: FAMILY,
                name: "family".into(),
                members: [BOB, CLEO].into(),
            },
            Group {
                id: WORK,
                name: "work".into(),
                members: BTreeSet::new(),
            },
        ],
        programs: vec![notes],
        ..State::default()
    }
}

/// Gives every change an id of its own, so that a test can name it later.
fn change(s: &State, id: u128, change: Change) -> Result<State> {
    s.after(
        &change,
        Stamp {
            by: Some(ADA),
            now: at(0),
            id: Uuid::from_u128(id),
        },
    )
}

fn role(name: &str) -> RoleName {
    RoleName::Program(name.into())
}

fn give(name: &str, to: Holder) -> Change {
    Change::Give(Give {
        program: "notes".into(),
        role: role(name),
        to,
        until: None,
        why: String::new(),
    })
}

/// Who gains and loses, in short: `+Bob page.edit`, `+@digest page.edit` a program, `*Bob page.edit` in more
/// cases, `/Bob page.edit` in fewer, `>Dan` is let in, `<Dan` is not any more,
/// `~page.edit` is less protected, `!` it manages, `nobody` does any more.
fn short(before: &State, after: &State) -> String {
    let person = |id: &Uuid| match before.person(*id) {
        Some(p) => p.name.clone(),
        None => "new".into(),
    };
    let name = |who: &Subject| match who {
        Subject::Person(id) => person(id),
        Subject::Program(id) => format!("@{id}"),
    };
    let e = weigh(before, after, at(0));
    let mut all = vec![];
    for p in &e.programs {
        all.extend(p.let_in.iter().map(|w| format!(">{}", person(w))));
        all.extend(p.shut_out.iter().map(|w| format!("<{}", person(w))));
        for (sign, list) in [
            ("+", &p.gains),
            ("+", &p.longer),
            ("-", &p.loses),
            ("-", &p.shorter),
            ("*", &p.freer),
            ("/", &p.stricter),
        ] {
            all.extend(list.iter().map(|(w, a)| format!("{sign}{} {a}", name(w))));
        }
        all.extend(
            p.weaker
                .iter()
                .map(|w| format!("~{} {}", w.action, w.who.len())),
        );
        all.extend(p.manages.then(|| "!".to_owned()));
        all.extend(p.nobody_manages.then(|| "nobody".to_owned()));
    }
    all.join(", ")
}

/// FR-303 as a table: a change, and who gains.
#[test]
fn who_gains() {
    let w = world();
    let with = |s: &State, id, c| change(s, id, c).unwrap();
    let editors = with(&w, 100, give("editor", Holder::Group(FAMILY)));
    let bob_too = with(&editors, 101, give("editor", Holder::Person(BOB)));
    let admins = with(&w, 102, give("admin", Holder::Group(WORK)));
    let for_a_week = Change::Give(Give {
        program: "notes".into(),
        role: role("editor"),
        to: Holder::Person(BOB),
        until: Some(at(7)),
        why: "moves the archive".into(),
    });
    let week = with(&w, 103, for_a_week.clone());
    let night = |actions: &[&str], id| Change::SetOwnRole {
        program: "notes".into(),
        id,
        name: "Night shift".into(),
        actions: actions.iter().map(|a| (*a).to_owned()).collect(),
    };
    let own = with(&w, 104, night(&["page.edit"], None));
    let own_id = Uuid::from_u128(104);
    let mine = Give {
        program: "notes".into(),
        role: RoleName::Own(own_id),
        to: Holder::Person(DAN),
        until: None,
        why: String::new(),
    };
    let own = with(&own, 105, Change::Give(mine));
    let mut suspended = w.clone();
    suspended.people[3].open = false;
    let mut invited = w.clone();
    invited.invited.push((Uuid::from_u128(77), [WORK].into()));
    let members = |who, groups: &[Uuid]| Change::Members {
        account: who,
        groups: groups.iter().copied().collect(),
    };
    let access = |everybody, groups: &[Uuid]| Change::Access {
        program: "notes".into(),
        access: Access {
            everybody,
            people: BTreeSet::new(),
            groups: groups.iter().copied().collect(),
        },
    };
    for (what, before, c, expected) in [
        (
            "to a group",
            &w,
            give("editor", Holder::Group(FAMILY)),
            "+Bob page.edit, +Cleo page.edit",
        ),
        (
            "lets in",
            &w,
            give("reader", Holder::Person(DAN)),
            ">Dan, +Dan page.read",
        ),
        (
            "manages",
            &w,
            give("admin", Holder::Person(BOB)),
            "+Bob page.edit, +Bob people.manage, !",
        ),
        ("twice", &editors, give("editor", Holder::Person(BOB)), ""),
        (
            "one of two",
            &bob_too,
            Change::Take(Uuid::from_u128(101)),
            "",
        ),
        (
            "the last one",
            &editors,
            Change::Take(Uuid::from_u128(100)),
            "-Bob page.edit, -Cleo page.edit",
        ),
        (
            "for longer",
            &week,
            give("editor", Holder::Person(BOB)),
            "+Bob page.edit",
        ),
        (
            "for less long",
            &with(&w, 9, give("editor", Holder::Person(BOB))),
            for_a_week,
            "-Bob page.edit",
        ),
        ("to nobody yet", &w, give("admin", Holder::Group(WORK)), ""),
        (
            "into a group that manages",
            &admins,
            members(DAN, &[WORK]),
            ">Dan, +Dan page.edit, +Dan page.read, +Dan people.manage, !",
        ),
        (
            "somebody suspended",
            &with(&suspended, 9, give("admin", Holder::Group(WORK))),
            members(DAN, &[WORK]),
            ">Dan, +Dan page.edit, +Dan page.read, +Dan people.manage, !",
        ),
        (
            "somebody new",
            &admins,
            Change::Invite([WORK].into()),
            ">new, +new page.edit, +new page.read, +new people.manage, !",
        ),
        (
            "somebody who has an invitation",
            &invited,
            give("admin", Holder::Group(WORK)),
            ">new, +new page.edit, +new page.read, +new people.manage, !",
        ),
        (
            "somebody new, no group",
            &w,
            Change::Invite(BTreeSet::new()),
            "",
        ),
        (
            "whoever comes",
            &with(&w, 9, give("reader", Holder::Everybody)),
            give("admin", Holder::Everybody),
            "+Ada page.edit, +Bob page.edit, +Cleo page.edit, +Dan page.edit, +new page.edit, +Ada people.manage, !",
        ),
        (
            "out of the group",
            &editors,
            members(BOB, &[]),
            "<Bob, -Bob page.edit, -Bob page.read",
        ),
        (
            "without the group",
            &editors,
            Change::RemoveGroup(FAMILY),
            "<Bob, <Cleo, -Bob page.edit, -Bob page.read, -Cleo page.edit, -Cleo page.read",
        ),
        (
            "everybody in",
            &w,
            access(true, &[]),
            ">Ada, >Dan, >new, +Ada page.read, +Dan page.read, +new page.read",
        ),
        ("still in by a role", &editors, access(false, &[]), ""),
        (
            "an own role grows",
            &own,
            night(&["page.edit", "people.manage"], Some(own_id)),
            "+Dan people.manage, !",
        ),
        (
            "an own role shrinks",
            &own,
            night(&["page.read"], Some(own_id)),
            "-Dan page.edit",
        ),
        (
            "an own role goes",
            &own,
            Change::RemoveOwnRole(own_id),
            "<Dan, -Dan page.edit, -Dan page.read",
        ),
    ] {
        let after = change(before, 200, c).unwrap();
        let mut got: Vec<_> = short(before, &after)
            .split(", ")
            .map(str::to_owned)
            .collect();
        let mut wanted: Vec<_> = expected.split(", ").map(str::to_owned).collect();
        if what == "whoever comes" {
            // Everybody gets both; the table names one of them.
            got.retain(|g| wanted.contains(g));
        }
        got.sort();
        wanted.sort();
        assert_eq!(got, wanted, "{what}");
    }
}

/// US4: what a new version of a program gives.
#[test]
fn who_gains_by_a_manifest() {
    let mut w = change(&world(), 1, give("editor", Holder::Person(BOB))).unwrap();
    w = change(&w, 2, give("admin", Holder::Person(ADA))).unwrap();
    let own = Change::SetOwnRole {
        program: "notes".into(),
        id: None,
        name: "Writers".into(),
        actions: ["page.edit".into()].into(),
    };
    w = change(&w, 3, own).unwrap();
    let mine = Give {
        program: "notes".into(),
        role: RoleName::Own(Uuid::from_u128(3)),
        to: Holder::Person(DAN),
        until: None,
        why: String::new(),
    };
    w = change(&w, 4, Change::Give(mine)).unwrap();
    let action = |level: &str| {
        Some(Node::map([
            ("title", Node::text("x")),
            ("level", Node::text(level)),
        ]))
    };
    let list = |all: &[&str]| Some(Node::texts(all.iter().copied()));
    type Edit<'a> = &'a dyn Fn(&mut Node);
    for (what, edit, expected) in [
        ("nothing", (&|_: &mut Node| ()) as Edit, ""),
        (
            "a new action in no role",
            &|n| set(n, "/actions/page.print", action("read")),
            "",
        ),
        (
            "a new one in a role",
            &|n| {
                set(n, "/actions/page.drop", action("change"));
                set(
                    n,
                    "/roles/editor/actions",
                    list(&["page.edit", "page.drop"]),
                );
            },
            "+Ada page.drop, +Bob page.drop",
        ),
        (
            "a role has less",
            &|n| set(n, "/roles/editor/actions", list(&[])),
            "-Ada page.edit, -Bob page.edit",
        ),
        (
            "an action is gone",
            &|n| {
                set(n, "/actions/page.edit", None);
                set(n, "/roles/editor/actions", list(&[]));
            },
            "",
        ),
        (
            "a role is gone",
            &|n| {
                set(n, "/roles/editor", None);
                set(n, "/roles/admin/includes", list(&["reader"]));
            },
            "-Ada page.edit, -Bob page.edit",
        ),
        (
            "it manages no more",
            &|n| {
                set(
                    n,
                    "/actions/people.manage/level",
                    Some(Node::text("change")),
                )
            },
            "!, ~people.manage 1",
        ),
        (
            "it reads more",
            &|n| set(n, "/actions/page.read/level", Some(Node::text("change"))),
            "",
        ),
        (
            "everyone gets more",
            &|n| {
                set(
                    n,
                    "/roles/reader/actions",
                    list(&["page.read", "page.edit"]),
                )
            },
            "+Cleo page.edit",
        ),
        (
            "renamed to what is new",
            &|n| {
                set(n, "/actions/page.edit", None);
                set(n, "/actions/page.write", action("change"));
                set(n, "/roles/editor/actions", list(&["page.write"]));
                set(
                    n,
                    "/renamed",
                    Some(Node::map([("page.edit", Node::text("page.write"))])),
                );
            },
            "+Ada page.write, +Bob page.write, +Dan page.write",
        ),
        (
            "renamed to what was there",
            &|n| {
                set(n, "/actions/page.edit", None);
                set(n, "/roles/editor/actions", list(&[]));
                set(
                    n,
                    "/renamed",
                    Some(Node::map([("page.edit", Node::text("people.manage"))])),
                );
            },
            "!, +Dan people.manage",
        ),
    ] {
        let mut after = w.clone();
        after.accept("notes", manifest(2, edit), at(0)).unwrap();
        assert_eq!(sorted(&short(&w, &after)), sorted(expected), "{what}");
    }
    // Then a safeguard goes that was there.
    let strict = |n: &mut Node| set(n, "/actions/page.edit/person_only", Some(Node::Bool(true)));
    w.accept("notes", manifest(2, strict), at(0)).unwrap();
    let mut after = w.clone();
    after.accept("notes", manifest(3, |_| ()), at(0)).unwrap();
    assert_eq!(short(&w, &after), "~page.edit 3");
}

fn sorted(all: &str) -> Vec<&str> {
    let mut all: Vec<&str> = all.split(", ").collect();
    all.sort_unstable();
    all
}

const HOME: Uuid = Uuid::from_u128(20);
const OFFICE: Uuid = Uuid::from_u128(21);
const RULE: Uuid = Uuid::from_u128(30);

fn from(networks: &[Uuid]) -> Unless {
    Unless {
        networks: networks.iter().copied().collect(),
        ..Unless::default()
    }
}

fn passkey() -> Unless {
    Unless {
        with: Some(Factor::Passkey),
        ..Unless::default()
    }
}

/// "Everybody", "manage", "in all programs": the rest is changed by a test.
fn sentence(unless: Unless) -> Sentence {
    Sentence {
        name: "Managing from home".into(),
        who: Whom::Everybody,
        what: What::From(Level::Manage),
        programs: None,
        unless,
    }
}

fn rule(is: Sentence) -> Change {
    Change::SetRule { id: Some(RULE), is }
}

fn network(id: Uuid, name: &str, ranges: &[&str]) -> Change {
    let ranges = ranges.iter().map(|r| Network::read_range(r).unwrap());
    Change::SetNetwork {
        id: Some(id),
        name: name.into(),
        ranges: ranges.collect(),
    }
}

/// Home, an office inside of it, and a program that knows where people are.
/// Bob is Administrator there.
fn at_home() -> State {
    let mut w = change(&world(), 1, give("admin", Holder::Person(BOB))).unwrap();
    for (id, name, range) in [
        (HOME, "Home", "192.168.0.0/16"),
        (OFFICE, "Office", "192.168.7.0/24"),
    ] {
        w.networks.push(Network {
            id,
            name: name.into(),
            ranges: vec![Network::read_range(range).unwrap()],
        });
    }
    w.programs[0].knows_where = true;
    w
}

fn with_rule(s: &State, is: Sentence) -> State {
    let mut s = s.clone();
    s.rules.push(Rule {
        id: RULE,
        is,
        made_by: Some(ADA),
        made_at: at(-1),
    });
    s
}

/// FR-305 for rules and networks: whoever loosens a fence gives something.
#[test]
fn who_gains_by_a_rule() {
    let w = at_home();
    let home = with_rule(&w, sentence(from(&[HOME])));
    let never = with_rule(&w, sentence(Unless::default()));
    let these = |who| Sentence {
        who: Whom::These([who].into()),
        ..sentence(from(&[HOME]))
    };
    let family = with_rule(&w, these(Holder::Group(FAMILY)));
    let keys = with_rule(
        &w,
        Sentence {
            who: Whom::Keys,
            what: What::Everything,
            ..sentence(from(&[HOME]))
        },
    );
    let edits = |actions: &[&str]| Sentence {
        what: What::Actions(actions.iter().map(|a| (*a).to_owned()).collect()),
        programs: Some(["notes".to_owned()].into()),
        ..sentence(from(&[HOME]))
    };
    let blind = |yes| Change::KnowsWhere {
        program: "notes".into(),
        yes,
    };
    let mut unknown = home.clone();
    unknown.programs[0].knows_where = false;
    let new = |is| Change::SetRule { id: None, is };
    for (what, before, c, expected) in [
        (
            "a fence",
            &w,
            new(sentence(from(&[HOME]))),
            "/Bob people.manage",
        ),
        (
            "for good",
            &w,
            new(sentence(Unless::default())),
            "-Bob people.manage, nobody",
        ),
        (
            "for somebody else",
            &w,
            new(these(Holder::Person(CLEO))),
            "",
        ),
        (
            "through a group",
            &w,
            new(these(Holder::Group(FAMILY))),
            "/Bob people.manage",
        ),
        (
            "keys, everywhere",
            &w,
            new(keys.rules[0].is.clone()),
            "/Bob page.edit, /Bob page.read, /Bob people.manage, /Cleo page.read",
        ),
        (
            "one action of one program",
            &w,
            new(edits(&["page.edit"])),
            "/Bob page.edit",
        ),
        (
            "another way in",
            &home,
            rule(sentence(Unless {
                with: Some(Factor::Passkey),
                ..from(&[HOME])
            })),
            "*Bob people.manage, !",
        ),
        (
            "any second factor instead of a passkey",
            &with_rule(&w, sentence(passkey())),
            rule(sentence(Unless {
                with: Some(Factor::SecondFactor),
                ..Unless::default()
            })),
            "*Bob people.manage, !",
        ),
        (
            "a passkey instead of home",
            &home,
            rule(sentence(passkey())),
            "*Bob people.manage, /Bob people.manage, !",
        ),
        (
            "a smaller network",
            &home,
            rule(sentence(from(&[OFFICE]))),
            "/Bob people.manage",
        ),
        (
            "one that lies in the other",
            &home,
            rule(sentence(from(&[HOME, OFFICE]))),
            "",
        ),
        (
            "a larger network",
            &home,
            network(HOME, "Home", &["192.168.0.0/16", "10.0.0.7"]),
            "*Bob people.manage, !",
        ),
        (
            "another name",
            &home,
            network(HOME, "At home", &["192.168.0.0/16"]),
            "",
        ),
        (
            "away again",
            &home,
            Change::RemoveRule(RULE),
            "*Bob people.manage, !",
        ),
        (
            "away again, for keys",
            &keys,
            Change::RemoveRule(RULE),
            "*Bob page.edit, *Bob page.read, *Bob people.manage, *Cleo page.read, !",
        ),
        (
            "out of the group that it names",
            &family,
            Change::Members {
                account: BOB,
                groups: [WORK].into(),
            },
            "*Bob people.manage, !",
        ),
        (
            "without the group that it names",
            &family,
            Change::RemoveGroup(FAMILY),
            "<Cleo, -Cleo page.read, *Bob people.manage, !",
        ),
        (
            "a role that a rule takes away again",
            &never,
            give("admin", Holder::Person(CLEO)),
            "+Cleo page.edit",
        ),
        (
            "a role that a rule limits",
            &home,
            give("admin", Holder::Person(CLEO)),
            "+Cleo page.edit, +Cleo people.manage, !",
        ),
        (
            "it does not know where people are",
            &home,
            blind(false),
            "-Bob people.manage, nobody",
        ),
        ("it does", &unknown, blind(true), "+Bob people.manage, !"),
    ] {
        let after = change(before, 200, c).unwrap();
        assert_eq!(sorted(&short(before, &after)), sorted(expected), "{what}");
    }

    // A rule takes a renamed action along, or the new name would lead past it.
    let fence = with_rule(&w, edits(&["page.edit"]));
    let renamed = |n: &mut Node| {
        let action = [("title", Node::text("x")), ("level", Node::text("change"))];
        set(n, "/actions/page.edit", None);
        set(n, "/actions/page.write", Some(Node::map(action)));
        set(
            n,
            "/roles/editor/actions",
            Some(Node::texts(["page.write"])),
        );
        let names = Node::map([("page.edit", Node::text("page.write"))]);
        set(n, "/renamed", Some(names));
    };
    let mut after = fence.clone();
    after.accept("notes", manifest(2, renamed), at(0)).unwrap();
    let limits = |s: &State| s.results(&BOB.into(), at(0))[0].limits[0].actions.clone();
    assert_eq!(limits(&fence), ["page.edit"]);
    assert_eq!(limits(&after), ["page.edit", "page.write"]);
    // Once: what an administrator takes out since then stays out.
    after.rules.clear();
    after.rules.extend(fence.rules.clone());
    after.accept("notes", manifest(3, renamed), at(1)).unwrap();
    assert_eq!(limits(&after), ["page.edit"]);
}

/// US4 for what an action asks for: less of it is more for whoever may do it.
#[test]
fn proofs_in_a_manifest() {
    let asks = |proof: Option<&str>, version| {
        manifest(version, |n| {
            set(n, "/actions/page.edit/proof", proof.map(Node::text));
        })
    };
    let w = change(&world(), 1, give("editor", Holder::Person(BOB))).unwrap();
    for (from, to, expected) in [
        (None, Some("again"), "/Bob page.edit"),
        (Some("again"), Some("second_factor"), "/Bob page.edit"),
        (Some("second_factor"), Some("again"), "*Bob page.edit"),
        (Some("again"), None, "*Bob page.edit"),
        (Some("again"), Some("again"), ""),
    ] {
        let (mut before, mut after) = (w.clone(), w.clone());
        before.accept("notes", asks(from, 2), at(0)).unwrap();
        after.accept("notes", asks(to, 3), at(0)).unwrap();
        assert_eq!(short(&before, &after), expected, "{from:?} {to:?}");
    }
}

/// US8.4: what somebody could do no more at once, from where they are.
#[test]
fn from_here() {
    let w = at_home();
    let (inside, outside) = ("192.168.1.2", "203.0.113.7");
    let mut strict = sentence(from(&[HOME]));
    strict.unless.with = Some(Factor::Passkey);
    for (unless, who, address, with, expected) in [
        (from(&[HOME]), BOB, inside, Factor::Password, None),
        (from(&[HOME]), BOB, outside, Factor::Password, Some(None)),
        (from(&[HOME]), CLEO, outside, Factor::Password, None),
        (
            strict.unless.clone(),
            BOB,
            outside,
            Factor::SecondFactor,
            Some(Some(Needed::Passkey)),
        ),
        (strict.unless, BOB, outside, Factor::Passkey, None),
        // Nobody can any more: that is told for everybody.
        (Unless::default(), BOB, outside, Factor::Passkey, None),
    ] {
        let after = with_rule(&w, sentence(unless.clone()));
        let c = Circumstances {
            from: address.parse().ok(),
            signed_in: Some(0),
            with: Some(with),
            ..Circumstances::default()
        };
        let here = weigh::from_here(&w, &after, who, &explain::at(&c, at(0), 0));
        let got = here.first().map(|h| h.needs);
        assert_eq!(got, expected, "{unless:?} {address} {with:?}");
        assert!(here.iter().all(|h| h.actions == ["people.manage"]));
    }
}

/// What a program gets of a rule, letter by letter, and what the pages say.
#[test]
fn what_a_rule_becomes() {
    let mut w = at_home();
    w.programs[0].heard = Some(Heard {
        at: at(0),
        has: None,
        is: At {
            epoch: 1,
            version: 1,
        },
        hash: vec![],
        mode: Mode::Idp,
        tells_where: true,
        reads: 1,
    });
    let is = Sentence {
        who: Whom::These([Holder::Group(FAMILY)].into()),
        ..sentence(Unless {
            networks: [HOME].into(),
            with: Some(Factor::Passkey),
            lately: true,
        })
    };
    let w = with_rule(&w, is);
    let rules = |w: &State| {
        let bundle = Bundle::of(w, &w.programs[0], at(0)).unwrap().content();
        bundle.split_once(r#""rules":"#).unwrap().1.to_owned()
    };
    let id = |n: u128| Uuid::from_u128(n).to_string();
    let (rule, bob, cleo) = (id(30), id(2), id(3));
    let more = r#"{"signed_in_with":"passkey"},{"signed_in_within":900}"#;
    let begin = format!(
        r#"[{{"id":"{rule}","who":{{"people":["{bob}","{cleo}"]}},"what":{{"level":"manage"}},"unless":["#
    );
    let end = "]}]}";
    assert_eq!(
        rules(&w),
        format!(r#"{begin}{{"network":["192.168.0.0/16"]}},{more}{end}"#)
    );
    let mut blind = w.clone();
    blind.programs[0].knows_where = false;
    assert_eq!(rules(&blind), format!("{begin}{more}{end}"), "T42");

    let concerned = |w: &State| w.concerned(&w.rules[0], at(0));
    assert_eq!(concerned(&w), [BOB].into(), "Cleo manages nothing anyway");
    let results = &w.results(&BOB.into(), at(0))[0];
    assert_eq!(results.actions.len(), 3);
    let limit = Limit {
        rule: RULE,
        actions: vec!["people.manage".into()],
    };
    assert_eq!(results.limits, [limit]);

    let ask = |w: &State, from: &str| {
        let c = Circumstances {
            from: from.parse().ok(),
            signed_in: None,
            with: Some(Factor::Password),
            ..Circumstances::default()
        };
        w.why(("notes", &BOB.into(), "people.manage"), (false, &c), at(0))
            .unwrap()
    };
    let met = |home| {
        Fact::Rule(
            RULE,
            vec![
                (Met::Network(HOME), home),
                (Met::With(Factor::Passkey), false),
                (Met::Lately, false),
            ],
        )
    };
    let why = ask(&w, "192.168.3.4");
    assert_eq!((why.yes, why.facts.last()), (true, Some(&met(true))));
    for (w, from) in [(&w, "203.0.113.7"), (&w, ""), (&blind, "192.168.3.4")] {
        let why = ask(w, from);
        assert_eq!((why.yes, why.facts.last()), (false, Some(&met(false))));
        assert_eq!(why.needs, Some(Needed::Again), "the easiest that would do");
    }
}

/// What is not possible is refused before anything is weighed.
#[test]
fn what_cannot_be() {
    let w = world();
    let own = |name: &str, actions: &[&str]| Change::SetOwnRole {
        program: "notes".into(),
        id: None,
        name: name.into(),
        actions: actions.iter().map(|a| (*a).to_owned()).collect(),
    };
    let until = |days| {
        Change::Give(Give {
            program: "notes".into(),
            role: role("reader"),
            to: Holder::Person(DAN),
            until: Some(at(days)),
            why: String::new(),
        })
    };
    let nobody = Uuid::from_u128(99);
    let new = |is| Change::SetRule { id: None, is };
    let named = |name: &str| Sentence {
        name: name.into(),
        ..sentence(passkey())
    };
    let of = |who| Sentence {
        who,
        ..sentence(passkey())
    };
    let to = |programs: Option<&[&str]>, actions: &[&str]| Sentence {
        what: What::Actions(actions.iter().map(|a| (*a).to_owned()).collect()),
        programs: programs.map(|all| all.iter().map(|p| (*p).to_owned()).collect()),
        ..sentence(passkey())
    };
    let net = |name: &str, ranges: &[&str]| match network(HOME, name, ranges) {
        Change::SetNetwork { name, ranges, .. } => Change::SetNetwork {
            id: None,
            name,
            ranges,
        },
        other => other,
    };
    let accept = Change::Accept {
        program: "notes".into(),
        version: 2,
    };
    for (c, kind) in [
        (give("boss", Holder::Person(DAN)), Kind::NotFound),
        (give("reader", Holder::Person(nobody)), Kind::NotFound),
        (give("reader", Holder::Group(nobody)), Kind::NotFound),
        (until(0), Kind::Invalid),
        (until(4000), Kind::Invalid),
        (Change::Take(nobody), Kind::NotFound),
        (own("editor", &["page.read"]), Kind::Exists),
        (own("Night", &[]), Kind::Invalid),
        (own(" ", &["page.read"]), Kind::Invalid),
        (own("Night", &["page.fly"]), Kind::Conflict),
        (Change::RemoveOwnRole(nobody), Kind::NotFound),
        (accept, Kind::Conflict),
        (Change::Invite([nobody].into()), Kind::NotFound),
        (Change::RemoveGroup(nobody), Kind::NotFound),
        (Change::RemoveRule(nobody), Kind::NotFound),
        (rule(sentence(from(&[]))), Kind::NotFound),
        (new(sentence(from(&[HOME]))), Kind::NotFound),
        (new(named(" ")), Kind::Invalid),
        (new(of(Whom::These([].into()))), Kind::Invalid),
        (
            new(of(Whom::These([Holder::Everybody].into()))),
            Kind::Invalid,
        ),
        (
            new(of(Whom::These([Holder::Person(nobody)].into()))),
            Kind::NotFound,
        ),
        (
            new(Sentence {
                who: Whom::Keys,
                ..sentence(passkey())
            }),
            Kind::Invalid,
        ),
        (new(to(None, &["page.read"])), Kind::Invalid),
        (
            new(to(Some(&["notes", "wiki"]), &["page.read"])),
            Kind::NotFound,
        ),
        (new(to(Some(&["notes"]), &["page.fly"])), Kind::Conflict),
        (new(to(Some(&["notes"]), &[])), Kind::Invalid),
        (new(to(Some(&[]), &["page.read"])), Kind::Invalid),
        (network(HOME, "Home", &["10.0.0.0/8"]), Kind::NotFound),
        (net("Home", &[]), Kind::Invalid),
        (net("", &["10.0.0.0/8"]), Kind::Invalid),
        (Change::RemoveNetwork(HOME), Kind::NotFound),
    ] {
        let done = change(&w, 1, c.clone());
        assert_eq!(done.err().and_then(|e| e.kind()), Some(kind), "{c:?}");
    }
    let home = with_rule(&at_home(), sentence(from(&[HOME])));
    for (c, kind) in [
        (new(sentence(passkey())), Kind::Exists),
        (net("home", &["10.0.0.0/8"]), Kind::Exists),
        (Change::RemoveNetwork(HOME), Kind::Precondition),
    ] {
        let done = change(&home, 1, c.clone());
        assert_eq!(done.err().and_then(|e| e.kind()), Some(kind), "{c:?}");
    }
    for text in [
        "",
        "home",
        "10.0.0.0/33",
        "::ffff:10.0.0.1",
        "10.0.0.0/8, ::1",
    ] {
        assert!(Network::read_range(text).is_err(), "{text:?}");
    }
    for (text, range) in [(" 10.0.0.7 ", "10.0.0.7/32"), ("fd00::1", "fd00::1/128")] {
        assert_eq!(Network::read_range(text).unwrap().to_string(), range);
    }
    let mut w = w;
    w.programs[0].catalogue = Catalogue::default();
    let done = change(&w, 1, give("reader", Holder::Person(DAN)));
    assert_eq!(done.err().and_then(|e| e.kind()), Some(Kind::Precondition));
}

/// Numbers by chance, always the same ones.
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }

    fn some<T: Copy + Ord>(&mut self, all: &[T]) -> BTreeSet<T> {
        all.iter().copied().filter(|_| self.below(2) == 0).collect()
    }
}

/// Who can do what, counted by hand: no evaluator, no weighing.
fn by_hand(s: &State) -> BTreeSet<Can> {
    let mut found = BTreeSet::new();
    let p = &s.programs[0];
    let m = p.catalogue.accepted().unwrap();
    for person in &s.people {
        let groups: Vec<_> = s
            .groups
            .iter()
            .filter(|g| g.members.contains(&person.id))
            .map(|g| g.id)
            .collect();
        let hits = |to: &Holder| match to {
            Holder::Everybody => true,
            Holder::Person(id) => *id == person.id,
            Holder::Group(id) => groups.contains(id),
            Holder::Program(_) => false,
        };
        let grants: Vec<_> = p
            .grants
            .iter()
            .filter(|g| g.holds(at(0)) && hits(&g.to))
            .collect();
        let access = &p.access;
        let let_in = access.everybody
            || access.people.contains(&person.id)
            || access.groups.iter().any(|g| groups.contains(g))
            || !grants.is_empty();
        let mut have = |name: &str| {
            let mut open = vec![name.to_owned()];
            while let Some(name) = open.pop() {
                let Some(role) = m.role(&name) else { continue };
                open.extend(role.includes.iter().cloned());
                let who = Subject::Person(person.id);
                found.extend(role.actions.iter().map(|a| (who.clone(), a.clone())));
            }
        };
        if let_in {
            have("reader");
        }
        let mut own = vec![];
        for g in grants {
            match &g.role {
                RoleName::Program(name) => have(name),
                RoleName::Own(id) => own.extend(p.own_role(*id)),
            }
        }
        for a in own.iter().flat_map(|r| &r.actions) {
            found.insert((person.id.into(), a.clone()));
        }
    }
    // A program has what was given to it by name, and nothing else.
    for g in p.grants.iter().filter(|g| g.holds(at(0))) {
        let Holder::Program(id) = &g.to else { continue };
        let actions = match &g.role {
            RoleName::Own(id) => p.own_role(*id).unwrap().actions.iter().cloned().collect(),
            RoleName::Program(name) => match name.as_str() {
                "reader" => vec!["page.read"],
                "editor" => vec!["page.read", "page.edit"],
                _ => vec!["page.read", "page.edit", "people.manage"],
            }
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        };
        let who = Subject::Program(id.clone());
        found.extend(actions.into_iter().map(|a| (who.clone(), a)));
    }
    found
}

/// FR-303: nothing is gained by a change that it does not name.
#[test]
fn changes_by_chance() {
    let people = [ADA, BOB, CLEO, DAN];
    let actions = ["page.read", "page.edit", "people.manage"];
    let mut c = Chance(7);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut w = programs::with_digest(world());
    for n in 0..2000 {
        let program = "notes".to_owned();
        let to = match c.below(8) {
            0 => Holder::Everybody,
            1 => Holder::Group(FAMILY),
            2 => Holder::Group(WORK),
            3 | 4 => Holder::Program("digest".into()),
            _ => Holder::Person(people[c.below(4)]),
        };
        let grants: Vec<_> = w.programs[0]
            .grants
            .iter()
            .filter(|g| g.holds(at(0)))
            .map(|g| g.id)
            .collect();
        let own: Vec<_> = w.programs[0]
            .own_roles
            .iter()
            .filter(|r| r.gone_at.is_none())
            .map(|r| r.id)
            .collect();
        let next = match c.below(8) {
            0 => {
                let role = match own.first() {
                    Some(id) if c.below(2) == 0 => RoleName::Own(*id),
                    _ => role(["reader", "editor", "admin"][c.below(3)]),
                };
                Change::Give(Give {
                    program,
                    role,
                    to,
                    until: None,
                    why: String::new(),
                })
            }
            1..=3 if !grants.is_empty() => Change::Take(grants[c.below(grants.len())]),
            4 => Change::SetOwnRole {
                program,
                id: own.first().copied(),
                name: "Night".into(),
                actions: [
                    actions[c.below(3)].to_owned(),
                    actions[c.below(3)].to_owned(),
                ]
                .into(),
            },
            5 if !own.is_empty() && c.below(4) == 0 => Change::RemoveOwnRole(own[0]),
            6 => Change::Access {
                program,
                access: Access {
                    everybody: c.below(5) == 0,
                    people: c.some(&people),
                    groups: c.some(&[FAMILY, WORK]),
                },
            },
            _ => Change::Members {
                account: people[c.below(4)],
                groups: c.some(&[FAMILY, WORK]),
            },
        };
        let after = change(&w, 1000 + n, next.clone()).unwrap();
        let effect = weigh(&w, &after, at(0));
        let mut named: BTreeMap<bool, BTreeSet<Can>> = BTreeMap::new();
        for p in effect.programs {
            named.insert(
                true,
                p.gains
                    .into_iter()
                    .filter(|(w, _)| *w != NEWCOMER.into())
                    .collect(),
            );
            named.insert(
                false,
                p.loses
                    .into_iter()
                    .filter(|(w, _)| *w != NEWCOMER.into())
                    .collect(),
            );
        }
        let (old, new) = (by_hand(&w), by_hand(&after));
        let gained: BTreeSet<_> = new.difference(&old).cloned().collect();
        let lost: BTreeSet<_> = old.difference(&new).cloned().collect();
        *kinds
            .entry(if gained.is_empty() { "no" } else { "yes" })
            .or_default() += 1;
        assert_eq!(named.remove(&true).unwrap_or_default(), gained, "{next:?}");
        assert_eq!(named.remove(&false).unwrap_or_default(), lost, "{next:?}");
        w = after;
    }
    assert!(kinds["yes"] > 100 && kinds["no"] > 100, "{kinds:?}");
}

/// Which cases there are to look at by hand: where, with what, lately or not.
fn everywhere() -> Vec<(&'static str, Factor, bool, bool)> {
    let mut all = vec![];
    for place in ["", "10.1.1.1", "10.2.2.2", "192.168.7.7", "203.0.113.7"] {
        for with in [Factor::Password, Factor::SecondFactor, Factor::Passkey] {
            all.extend([true, false].map(|lately| (place, with, lately, false)));
        }
        all.push((place, Factor::Password, false, true));
    }
    all
}

/// Whether a rule lets somebody through, by reading its sentence.
fn lets_through(
    s: &State,
    r: &Rule,
    (who, action): (&Subject, &str),
    (place, with, lately, key): (&str, Factor, bool, bool),
) -> bool {
    let person = |one: &Uuid| *who == Subject::Person(*one);
    let member = |g: &Uuid| s.group(*g).is_some_and(|g| g.members.iter().any(person));
    let concerns = match &r.is.who {
        Whom::Everybody => true,
        Whom::Keys => key,
        Whom::These(all) => all.iter().any(|h| match h {
            Holder::Person(id) => person(id),
            Holder::Group(g) => member(g),
            Holder::Everybody | Holder::Program(_) => false,
        }),
    };
    let what = match &r.is.what {
        What::Everything => true,
        What::From(Level::Manage) => action == "people.manage",
        What::From(_) => action != "page.read",
        What::Actions(all) => all.contains(action),
    };
    if !concerns || !what {
        return true;
    }
    let unless = &r.is.unless;
    // The two networks of this test, by their first numbers.
    let there = s.programs[0].knows_where
        && unless.networks.iter().any(|id| {
            let ranges = &s.network(*id).unwrap().ranges;
            ranges.iter().any(|r| {
                let text = r.to_string();
                let begin = text
                    .trim_end_matches(".0.0/16")
                    .trim_end_matches(".0.0.0/8");
                place.starts_with(&format!("{begin}."))
            })
        });
    there || !key && (unless.with.is_some_and(|w| with >= w) || unless.lately && lately)
}

/// FR-305: the same as `changes_by_chance`, for rules and networks. Everything
/// is counted by hand again, in every case.
#[test]
fn rules_by_chance() {
    let people = [ADA, BOB, CLEO, DAN];
    let mut c = Chance(11);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut w = programs::with_digest(at_home());
    let all = everywhere();
    for n in 0..2000 {
        let next = match c.below(8) {
            0 => {
                let networks = c.some(&[HOME, OFFICE]);
                let who = match c.below(4) {
                    0 => Whom::Everybody,
                    1 => Whom::Keys,
                    2 => Whom::These([Holder::Group([FAMILY, WORK][c.below(2)])].into()),
                    _ => Whom::These([Holder::Person(people[c.below(4)])].into()),
                };
                let keys = who == Whom::Keys;
                let with = [None, Some(Factor::SecondFactor), Some(Factor::Passkey)];
                let what = match c.below(4) {
                    0 => What::Everything,
                    1 => What::From(Level::Manage),
                    2 => What::From(Level::Change),
                    _ => What::Actions(["page.edit".to_owned()].into()),
                };
                let one = matches!(what, What::Actions(_)) || c.below(2) == 0;
                let is = Sentence {
                    name: format!("Rule {n}"),
                    who,
                    what,
                    programs: one.then(|| ["notes".to_owned()].into()),
                    unless: Unless {
                        networks,
                        with: with[c.below(3)].filter(|_| !keys),
                        lately: c.below(3) == 0 && !keys,
                    },
                };
                let there = w.rules.first().filter(|_| c.below(2) == 0);
                let id = there.map(|r| r.id);
                Change::SetRule { id, is }
            }
            1 | 2 if !w.rules.is_empty() => Change::RemoveRule(w.rules[c.below(w.rules.len())].id),
            3 => {
                let ranges = ["10.0.0.0/8", "10.1.0.0/16", "192.168.0.0/16"];
                let mut some = c.some(&ranges);
                some.insert(ranges[c.below(3)]);
                let some: Vec<&str> = some.into_iter().collect();
                let which = [(HOME, "Home"), (OFFICE, "Office")][c.below(2)];
                network(which.0, which.1, &some)
            }
            4 => Change::KnowsWhere {
                program: "notes".into(),
                yes: c.below(3) > 0,
            },
            5 => {
                let to = match c.below(5) {
                    4 => Holder::Program("digest".into()),
                    n => Holder::Person(people[n]),
                };
                give(["reader", "editor", "admin"][c.below(3)], to)
            }
            6 => match w.programs[0].grants.iter().find(|g| g.holds(at(0))) {
                Some(g) => Change::Take(g.id),
                None => continue,
            },
            _ => Change::Members {
                account: people[c.below(4)],
                groups: c.some(&[FAMILY, WORK]),
            },
        };
        let after = change(&w, 1000 + n, next.clone()).unwrap();
        // In which cases each of them can do it.
        let count = |s: &State| -> BTreeMap<Can, Vec<bool>> {
            let open = |(who, action): &Can, case: (_, _, _, bool)| {
                let mut rules = s.rules.iter();
                // A program comes as a key does, and never in person.
                let comes = case.3 || matches!(who, Subject::Person(_));
                comes && rules.all(|r| lets_through(s, r, (who, action), case))
            };
            let have = by_hand(s).into_iter();
            have.map(|one| {
                let cases = all.iter().map(|case| open(&one, *case)).collect();
                (one, cases)
            })
            .collect()
        };
        let (old, new) = (count(&w), count(&after));
        let mut expected = [(); 4].map(|()| BTreeSet::new());
        let one: BTreeSet<_> = old.keys().chain(new.keys()).cloned().collect();
        let none = vec![false; all.len()];
        for who in one {
            let (was, is) = (
                old.get(&who).unwrap_or(&none),
                new.get(&who).unwrap_or(&none),
            );
            let differs = |a: &[bool], b: &[bool]| a.iter().zip(b).any(|(a, b)| *a && !*b);
            let [gains, loses, freer, stricter] = &mut expected;
            match (was.contains(&true), is.contains(&true)) {
                (false, true) => drop(gains.insert(who)),
                (true, false) => drop(loses.insert(who)),
                (true, true) => {
                    if differs(is, was) {
                        freer.insert(who.clone());
                    }
                    if differs(was, is) {
                        stricter.insert(who);
                    }
                }
                _ => {}
            }
        }
        let effect = weigh(&w, &after, at(0));
        let p = effect.programs.first().cloned().unwrap_or_default();
        let named = [p.gains, p.loses, p.freer, p.stricter].map(|list| {
            let list = list.into_iter().filter(|(who, _)| *who != NEWCOMER.into());
            list.collect::<BTreeSet<_>>()
        });
        assert_eq!(named, expected, "{next:?}");
        let more = expected[0].iter().chain(&expected[2]);
        let manages = more.clone().any(|(_, a)| a == "people.manage");
        assert_eq!(p.manages, manages, "{next:?}");
        *kinds
            .entry(if more.count() > 0 { "yes" } else { "no" })
            .or_default() += 1;
        w = after;
    }
    assert!(kinds["yes"] > 100 && kinds["no"] > 100, "{kinds:?}");
}

/// US3: every step, and what comes closest.
#[test]
fn why_not() {
    let mut w = change(&world(), 1, give("editor", Holder::Group(FAMILY))).unwrap();
    let is = At {
        epoch: 1,
        version: 1,
    };
    w.programs[0].heard = Some(Heard {
        at: at(0),
        has: Some(is),
        is,
        hash: vec![],
        mode: Mode::Idp,
        tells_where: false,
        reads: 1,
    });
    let nowhere = Circumstances::default();
    let ask = |w: &State, who: Uuid, action, key| {
        w.why(("notes", &who.into(), action), (key, &nowhere), at(0))
            .unwrap()
    };
    let why = ask(&w, BOB, "page.edit", false);
    assert!(why.yes);
    let through = Through {
        role: role("editor"),
        to: Some(Holder::Group(FAMILY)),
        until: None,
        why: String::new(),
        used_at: None,
    };
    let family = Holder::Group(FAMILY);
    assert_eq!(
        why.facts,
        [
            Fact::Fresh(true, Some(at(0))),
            Fact::Known(true),
            Fact::LetIn(vec![family.clone(), family]),
            Fact::Has(Some(through)),
        ]
    );
    assert_eq!(why.roles, [role("editor"), role("admin")]);

    let why = ask(&w, DAN, "page.edit", false);
    assert_eq!(
        (why.yes, why.facts.last()),
        (false, Some(&Fact::LetIn(vec![])))
    );
    let why = ask(&w, BOB, "people.manage", false);
    assert_eq!((why.yes, why.facts.last()), (false, Some(&Fact::Has(None))));
    let why = ask(&w, BOB, "page.fly", false);
    assert_eq!(
        (why.yes, why.facts.last()),
        (false, Some(&Fact::Known(false)))
    );

    // What they had until a moment ago.
    let taken = change(&w, 2, Change::Take(Uuid::from_u128(1))).unwrap();
    let why = ask(&taken, BOB, "page.edit", false);
    assert_eq!((why.yes, why.had.len()), (false, 1));

    w.programs[0].heard = None;
    let why = ask(&w, BOB, "page.edit", false);
    assert_eq!(why.facts, [Fact::Fresh(false, None)], "it never asked");
}

/// The words of the contract, letter by letter.
#[test]
fn a_bundle() {
    let mut w = change(&world(), 1, give("editor", Holder::Person(BOB))).unwrap();
    w.people[3].open = false;
    w.programs[0].access.people.insert(DAN);
    let bundle = Bundle::of(&w, &w.programs[0], at(0)).unwrap();
    let id = |n: u128| Uuid::from_u128(n).to_string();
    let expected = format!(
        r#"{{"format":1,"program":"notes","epoch":4,"version":7,"manifest":1,
        "fresh":{{"manage":900,"other":86400}},"help":["Ada"],
        "actions":{{"page.edit":{{"level":"change"}},"page.read":{{"level":"read"}},
        "people.manage":{{"level":"manage"}}}},"things":{{}},
        "roles":{{"admin":["page.edit","page.read","people.manage"],
        "editor":["page.edit","page.read"],"reader":["page.read"]}},
        "everyone":["reader"],
        "people":{{"{}":[{{"id":"{}","role":"editor"}}],"{}":[]}},"rules":[]}}"#,
        id(2),
        id(1),
        id(3)
    );
    let expected: String = expected.lines().map(str::trim_start).collect();
    let seven = At {
        epoch: 4,
        version: 7,
    };
    assert_eq!(bundle.text(seven, 1, ISSUER), expected);
    let content = expected.replace(r#""epoch":4,"version":7,"#, "");
    assert_eq!(bundle.content(), content);

    // The second format is the first with the keys; nothing is new without any.
    let second = |keys: &str| {
        let end = format!(r#""rules":[],"keys":{keys}}}"#);
        let text = expected.replace(r#""rules":[]}"#, &end);
        text.replace(r#""format":1"#, r#""format":2"#)
    };
    assert_eq!(bundle.text(seven, 2, ISSUER), second("{}"));
    w.keys = vec![key(7, BOB)];
    let bundle = Bundle::of(&w, &w.programs[0], at(0)).unwrap();
    assert_eq!(bundle.text(seven, 1, ISSUER), expected);
    assert_ne!(
        bundle.content(),
        content,
        "whatever it reads, a key is news"
    );
    let keys = format!(
        r#"{{"{}":{{"sub":"{}","name":"claude","agent":true,"until":1800864000,
        "actions":["page.edit","page.read"],
        "secrets":[{{"hash":"0102"}},{{"hash":"ff","until":1800003600}}]}}}}"#,
        Uuid::from_u128(7).simple(),
        id(2),
    );
    let keys: String = keys.lines().map(str::trim_start).collect();
    assert_eq!(bundle.text(seven, 2, ISSUER), second(&keys));
}

/// A key of somebody that may change things in the notes for ten days.
fn key(id: u128, owner: Uuid) -> Key {
    Key {
        id: Uuid::from_u128(id),
        owner,
        name: "claude".into(),
        agent: true,
        until: Some(at(10)),
        secrets: vec![
            (vec![1, 2], None),
            (vec![255], Some(at(0) + Duration::HOUR)),
        ],
        limits: vec![KeyLimit {
            program: "notes".into(),
            level: Some(Level::Change),
            actions: BTreeSet::new(),
        }],
    }
}

/// Only what works is in a bundle (FR-502, T32).
#[test]
fn keys_in_a_bundle() {
    let mut w = change(&world(), 1, give("editor", Holder::Person(BOB))).unwrap();
    let keys = |w: &State, now| {
        let p = &w.programs[0];
        let bundle = Bundle::of(w, p, now).unwrap();
        let text = bundle.text(
            At {
                epoch: 1,
                version: 1,
            },
            2,
            ISSUER,
        );
        text.split_once(r#""keys":"#).unwrap().1.to_owned()
    };
    w.keys = vec![key(7, BOB), key(8, DAN)];
    let text = keys(&w, at(0));
    let has = |id: u128| text.contains(&Uuid::from_u128(id).simple().to_string());
    assert!(has(7) && !has(8), "Dan may not use the program: {text}");
    assert!(
        !keys(&w, at(1)).contains("ff"),
        "the older secret has ended"
    );
    assert_eq!(keys(&w, at(10)), "{}}", "the key has ended");

    let of = |level, chosen: &[&str]| {
        let mut key = key(7, BOB);
        key.limits[0].level = level;
        key.limits[0].actions = chosen.iter().map(|a| (*a).to_owned()).collect();
        let names = key.actions(&w.programs[0], at(0)).unwrap();
        names.into_iter().collect::<Vec<_>>().join(" ")
    };
    for (level, chosen, expected) in [
        (Some(Level::Read), &[][..], "page.read"),
        (Some(Level::Change), &[], "page.edit page.read"),
        (None, &["page.edit"], "page.edit"),
        (None, &["people.manage", "page.gone"], "people.manage"),
        (
            Some(Level::Read),
            &["people.manage"],
            "page.read people.manage",
        ),
    ] {
        assert_eq!(of(level, chosen), expected);
    }
    let wiki = Program {
        id: "wiki".into(),
        ..w.programs[0].clone()
    };
    assert!(key(7, BOB).actions(&wiki, at(0)).is_none());

    let mut suspended = w.clone();
    let bob = suspended.people.iter_mut().find(|p| p.id == BOB);
    bob.unwrap().open = false;
    assert_eq!(keys(&suspended, at(0)), "{}}");
}

/// What can still be done without a role that is given or taken.
#[test]
fn what_stays() {
    let w = change(&world(), 1, give("editor", Holder::Group(FAMILY))).unwrap();
    let c = give("editor", Holder::Person(BOB));
    let both = change(&w, 2, c.clone()).unwrap();
    let show = |all: Vec<Stay>| -> Vec<String> {
        let one = |s: Stay| format!("{} by {} {:?}", s.action, s.by.role, s.by.to.is_some());
        all.into_iter().map(one).collect()
    };
    let expected = ["page.edit by editor true", "page.read by editor true"];
    assert_eq!(show(stays(&w, &both, &c, at(0))), expected);
    let take = Change::Take(Uuid::from_u128(2));
    assert_eq!(show(stays(&both, &w, &take, at(0))), expected);
}
