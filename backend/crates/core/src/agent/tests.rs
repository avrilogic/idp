//! The rules of a key, without a store.

use super::*;
use crate::kernel::Duration;

const NOW: Time = Time::UNIX_EPOCH;
/// In days: no end.
const FOREVER: i64 = 1_000_000;

fn action(name: &str, level: Option<Level>) -> Action {
    Action {
        name: name.into(),
        title: name.into(),
        level,
        for_keys: true,
        mine: true,
        roles: vec![],
    }
}

fn notes() -> Place {
    Place {
        id: "notes".into(),
        name: "Field Notes".into(),
        actions: vec![
            action("page.read", Some(Level::Read)),
            action("page.edit", Some(Level::Change)),
            action("people.manage", None),
            Action {
                mine: false,
                ..action("page.print", Some(Level::Read))
            },
            Action {
                for_keys: false,
                ..action("account.delete", Some(Level::Change))
            },
        ],
        ..Place::default()
    }
}

fn limit(level: Option<Level>, actions: &[&str]) -> Limit {
    Limit {
        program: "notes".into(),
        level,
        actions: actions.iter().map(|a| (*a).to_owned()).collect(),
        used_at: None,
    }
}

fn days(n: i64) -> Option<Time> {
    Some(NOW + Duration::days(n))
}

fn wanted(until: Option<Time>, limits: Vec<Limit>) -> Wanted {
    Wanted {
        name: " claude ".into(),
        until,
        limits,
    }
}

fn make(agent: bool, w: Wanted) -> Result<Key> {
    let ids = (
        TenantId(Uuid::nil()),
        Uuid::from_u128(1),
        Uuid::from_u128(2),
    );
    Key::new(ids, (agent, None), w, &[notes()], NOW)
}

fn reading() -> Vec<Limit> {
    vec![limit(Some(Level::Read), &[])]
}

fn kind<T>(r: Result<T>) -> Option<Kind> {
    r.err().and_then(|e| e.kind())
}

/// FR-501, FR-502.
#[test]
fn what_a_key_can_be() {
    let key = make(true, wanted(days(90), reading())).unwrap();
    assert_eq!(key.data().name, "claude");
    for agent in [true, false] {
        make(agent, wanted(None, reading())).unwrap();
        make(agent, wanted(days(2000), reading())).unwrap();
    }
    let chosen = |name: &str| vec![limit(None, &[name])];
    make(true, wanted(days(1), chosen("people.manage"))).unwrap();
    for (says, agent, until, limits) in [
        ("an end that is over", true, days(0), reading()),
        ("no program", true, days(1), vec![]),
        ("nothing in it", true, days(1), vec![limit(None, &[])]),
        ("twice", true, days(1), [reading(), reading()].concat()),
        ("no such action", true, days(1), chosen("page.burn")),
        ("not theirs", true, days(1), chosen("page.print")),
        ("never by a key", true, days(1), chosen("account.delete")),
        (
            "no such program",
            true,
            days(1),
            vec![Limit::of("wiki", Level::Read)],
        ),
    ] {
        let made = make(agent, wanted(until, limits));
        assert_eq!(kind(made), Some(Kind::Invalid), "{says}");
    }
    for name in ["", " ", "a\nb", &"x".repeat(51)] {
        let w = Wanted {
            name: name.into(),
            ..wanted(days(1), reading())
        };
        assert_eq!(kind(make(true, w)), Some(Kind::Invalid), "{name:?}");
    }
}

/// T32: what opens something is told apart from what closes it.
#[test]
fn wider_or_not() {
    let start = vec![limit(Some(Level::Read), &["page.edit"])];
    let start = make(true, wanted(days(90), start)).unwrap();
    for (says, until, limits, wider) in [
        (
            "the same",
            90,
            vec![limit(Some(Level::Read), &["page.edit"])],
            false,
        ),
        ("one less", 90, reading(), false),
        ("sooner", 30, reading(), false),
        ("later", 91, reading(), true),
        ("no end", FOREVER, reading(), true),
        (
            "a higher level",
            90,
            vec![limit(Some(Level::Change), &[])],
            true,
        ),
        (
            "one more",
            90,
            vec![limit(Some(Level::Read), &["page.edit", "people.manage"])],
            true,
        ),
        (
            "instead of the level",
            90,
            vec![limit(None, &["page.edit"])],
            false,
        ),
        (
            "what the level covers, one by one",
            90,
            vec![limit(None, &["page.read", "page.edit"])],
            false,
        ),
    ] {
        let mut key = start.clone();
        let until = days(until).filter(|_| until != FOREVER);
        let w = wanted(until, limits);
        assert_eq!(key.change(w, &[notes()], NOW).unwrap(), wider, "{says}");
        assert_eq!(key.data().version, 2);
    }
}

/// Somebody lost a role, or the program is away: the key can still be changed.
#[test]
fn what_it_had_may_stay() {
    let start = vec![limit(Some(Level::Read), &["page.edit"])];
    let mut key = make(true, wanted(days(90), start.clone())).unwrap();
    let mut place = notes();
    place.actions[1].mine = false;
    assert!(
        !key.change(wanted(days(80), start.clone()), &[place.clone()], NOW)
            .unwrap()
    );
    assert!(!key.change(wanted(days(70), start), &[], NOW).unwrap());
    // But it does not come back once it is gone.
    key.change(wanted(days(70), reading()), &[place.clone()], NOW)
        .unwrap();
    let again = vec![limit(Some(Level::Read), &["page.edit"])];
    let again = key.change(wanted(days(70), again), &[place], NOW);
    assert_eq!(kind(again), Some(Kind::Invalid));
}

#[test]
fn a_new_secret() {
    let mut key = make(true, wanted(days(90), reading())).unwrap();
    key.begin_with(vec![1]);
    key.renew(vec![2], true, NOW).unwrap();
    let ends = |key: &Key| {
        let all = key.data().secrets.iter();
        all.map(|s| (s.hash[0], s.until)).collect::<Vec<_>>()
    };
    assert_eq!(ends(&key), [(2, None), (1, days(1))]);
    // The third puts an end to the first, whatever the first was promised.
    key.renew(vec![3], true, NOW).unwrap();
    assert_eq!(ends(&key), [(3, None), (2, days(1))]);
    key.renew(vec![4], false, NOW).unwrap();
    assert_eq!(ends(&key), [(4, None)]);
    let late = NOW + Duration::days(90);
    assert_eq!(
        kind(key.renew(vec![5], true, late)),
        Some(Kind::Precondition)
    );
}

#[test]
fn one_thing_more() {
    let mut key = make(true, wanted(days(90), reading())).unwrap();
    key.allow("notes", "page.edit", &[notes()]).unwrap();
    assert_eq!(
        key.data().limits,
        [limit(Some(Level::Read), &["page.edit"])]
    );
    let not_theirs = key.allow("notes", "page.print", &[notes()]);
    assert_eq!(kind(not_theirs), Some(Kind::Invalid));
    assert_eq!(key.data().version, 2);
}

/// T59: an app that is connected stays with its program.
#[test]
fn a_connection_has_one_program() {
    let places = [
        notes(),
        Place {
            id: "wiki".into(),
            ..notes()
        },
    ];
    let connect_until = |until, limits| {
        let ids = (
            TenantId(Uuid::nil()),
            Uuid::from_u128(1),
            Uuid::from_u128(2),
        );
        let client = Some("https://app.example/client.json".to_owned());
        Key::new(ids, (true, client), wanted(until, limits), &places, NOW)
    };
    let connect = |limits| connect_until(days(90), limits);
    let wiki = || Limit::of("wiki", Level::Read);
    let both = || [reading(), vec![wiki()]].concat();
    assert_eq!(kind(connect(both())), Some(Kind::Forbidden));
    let mut key = connect(reading()).unwrap();
    for limits in [both(), vec![wiki()]] {
        let changed = key.change(wanted(days(90), limits), &places, NOW);
        assert_eq!(kind(changed), Some(Kind::Forbidden));
    }
    let allowed = key.allow("wiki", "page.edit", &places);
    assert_eq!(kind(allowed), Some(Kind::Forbidden));
    key.allow("notes", "page.edit", &places).unwrap();
    // FR-501: and it always has an end.
    connect_until(days(366), reading()).unwrap();
    for until in [None, days(367)] {
        assert_eq!(kind(connect_until(until, reading())), Some(Kind::Invalid));
        let changed = key.change(wanted(until, reading()), &places, NOW);
        assert_eq!(kind(changed), Some(Kind::Invalid));
    }
    let mut by_hand = make(true, wanted(days(90), reading())).unwrap();
    by_hand
        .change(wanted(days(90), both()), &places, NOW)
        .unwrap();
}

/// T56: nothing in a name turns round what stands beside it.
#[test]
fn names_without_tricks() {
    let name = |name: &str| {
        let w = Wanted {
            name: name.into(),
            ..wanted(days(1), reading())
        };
        make(true, w).map(|k| k.data().name.clone())
    };
    let tricky = " Cl\u{200b}au\u{feff}de \u{202e}\u{2066}\u{a0}is\u{2028}\u{61c}\u{200f}good ";
    assert_eq!(name(tricky).unwrap(), "Claude is good");
    assert_eq!(kind(name("\u{202e}\u{2069}")), Some(Kind::Invalid));
    assert_eq!(name("Ada’s “agent”").unwrap(), "Ada’s “agent”");
}

#[test]
fn what_the_log_says() {
    let limits = vec![limit(Some(Level::Read), &["page.edit"])];
    let key = make(true, wanted(days(90), limits)).unwrap();
    let id = Uuid::from_u128(1);
    let says = format!("agent:{id} \"claude\"; notes: read page.edit; until 1970-04-01");
    assert_eq!(key.words(), says);
}
