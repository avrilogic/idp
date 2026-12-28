//! Programs that work for themselves, with roles of their own
//! (specs/016-service-identity).

use super::*;

const DIGEST: &str = "digest";

fn digest() -> Holder {
    Holder::Program(DIGEST.into())
}

fn new_rule(is: Sentence) -> Change {
    Change::SetRule { id: None, is }
}

fn point(n: u8) -> PublicKey {
    PublicKey {
        x: format!("x{n}"),
        y: format!("y{n}"),
    }
}

fn heard(reads: i64) -> Heard {
    let is = At {
        epoch: 1,
        version: 1,
    };
    Heard {
        at: at(0),
        has: Some(is),
        is,
        hash: vec![],
        mode: Mode::Idp,
        tells_where: false,
        reads,
    }
}

/// Digest beside Field Notes, with a key of its own. Field Notes lets programs
/// in.
pub(super) fn with_digest(mut s: State) -> State {
    s.programs[0].heard = Some(heard(3));
    s.programs.push(Program {
        id: DIGEST.into(),
        name: "Digest".into(),
        proves_with: vec![point(1)],
        ..Program::default()
    });
    s
}

/// FR-1602, FR-1603: what a program gets, and what it does not.
#[test]
fn who_gains() {
    let w = with_digest(world());
    let with = |s: &State, id, c| change(s, id, c).unwrap();
    let writes = with(&w, 100, give("editor", digest()));
    let manages = with(&w, 100, give("admin", digest()));
    let everybody = Access {
        everybody: true,
        ..Access::default()
    };
    let never = |who, level| {
        new_rule(Sentence {
            name: "Not by itself".into(),
            who,
            what: What::From(level),
            programs: None,
            unless: Unless::default(),
        })
    };
    let own = Change::SetOwnRole {
        program: "notes".into(),
        id: None,
        name: "Night shift".into(),
        actions: ["page.edit".into()].into(),
    };
    let own = with(&w, 104, own);
    let own_id = Uuid::from_u128(104);
    let own = with(
        &own,
        105,
        Change::Give(Give {
            program: "notes".into(),
            role: RoleName::Own(own_id),
            to: digest(),
            until: None,
            why: String::new(),
        }),
    );
    let more = Change::SetOwnRole {
        program: "notes".into(),
        id: Some(own_id),
        name: "Night shift".into(),
        actions: ["page.edit".into(), "people.manage".into()].into(),
    };
    let edit = "+@digest page.edit, +@digest page.read";
    for (what, before, c, expected) in [
        ("a role", &w, give("editor", digest()), edit),
        (
            "one that manages",
            &w,
            give("admin", digest()),
            "+@digest page.edit, +@digest page.read, +@digest people.manage, !",
        ),
        (
            "taken again",
            &writes,
            Change::Take(Uuid::from_u128(100)),
            "-@digest page.edit, -@digest page.read",
        ),
        (
            "what is given to everybody is for people",
            &writes,
            give("reader", Holder::Everybody),
            ">Ada, >Dan, >new, +Ada page.read, +Dan page.read, +new page.read",
        ),
        (
            "and so is being let in",
            &w,
            Change::Access {
                program: "notes".into(),
                access: everybody,
            },
            ">Ada, >Dan, >new, +Ada page.read, +Dan page.read, +new page.read",
        ),
        ("an own role grows", &own, more, "+@digest people.manage, !"),
        (
            "the own role goes",
            &own,
            Change::RemoveOwnRole(own_id),
            "-@digest page.edit",
        ),
        (
            "a rule for keys and programs",
            &manages,
            never(Whom::Keys, Level::Manage),
            "-@digest people.manage",
        ),
        (
            "a rule for people",
            &manages,
            never(Whom::These([Holder::Person(BOB)].into()), Level::Manage),
            "",
        ),
    ] {
        let after = change(before, 200, c).unwrap();
        assert_eq!(sorted(&short(before, &after)), sorted(expected), "{what}");
    }

    // Signing in is nothing that a program could do.
    let mut factor = sentence(passkey());
    factor.who = Whom::Everybody;
    factor.what = What::From(Level::Change);
    let after = with(&writes, 201, new_rule(factor));
    assert!(short(&writes, &after).contains("-@digest page.edit"));
}

/// T40, FR-1603: a new version of a program that would give another program more
/// waits for an administrator.
#[test]
fn a_manifest_that_gives_a_program_more() {
    let w = with_digest(world());
    let w = change(&w, 100, give("editor", digest())).unwrap();
    let new = |edit: &dyn Fn(&mut Node)| {
        let mut after = w.clone();
        after.accept("notes", manifest(2, edit), at(0)).unwrap();
        (weigh(&w, &after, at(0)).gives(), short(&w, &after))
    };
    let drop = Node::map([("title", Node::text("x")), ("level", Node::text("change"))]);
    let more = |n: &mut Node| {
        set(n, "/actions/page.drop", Some(drop.clone()));
        let both = Node::texts(["page.edit", "page.drop"]);
        set(n, "/roles/editor/actions", Some(both));
    };
    assert_eq!(new(&more), (true, "+@digest page.drop".into()));
    assert_eq!(new(&|_| ()), (false, String::new()));

    // Never by anything but a person in front of it.
    let person = |n: &mut Node| set(n, "/actions/page.edit/person_only", Some(Node::Bool(true)));
    assert_eq!(new(&person), (false, "-@digest page.edit".into()));
    // And neither what wants somebody to have signed in just now.
    let proof = |n: &mut Node| set(n, "/actions/page.edit/proof", Some(Node::text("again")));
    let (gives, says) = new(&proof);
    assert!(!gives && says.contains("-@digest page.edit"), "{says}");
}

/// That a program still manages helps nobody.
#[test]
fn nobody_manages() {
    let w = with_digest(world());
    let w = change(&w, 1, give("admin", Holder::Person(ADA))).unwrap();
    let w = change(&w, 2, give("admin", digest())).unwrap();
    let after = change(&w, 3, Change::Take(Uuid::from_u128(1))).unwrap();
    assert!(short(&w, &after).contains("nobody"));
    // Nor is there anybody to miss if only a program did.
    let alone = change(&after, 4, Change::Take(Uuid::from_u128(2))).unwrap();
    assert!(!short(&after, &alone).contains("nobody"));
}

/// FR-1601, US1.6, US1.7.
#[test]
fn what_cannot_be() {
    let good = with_digest(world());
    assert!(change(&good, 1, give("reader", digest())).is_ok());
    let kind = |s: &State, c| change(s, 1, c).unwrap_err().kind();

    let itself = give("reader", Holder::Program("notes".into()));
    assert_eq!(kind(&good, itself), Some(Kind::Invalid));
    let gone = give("reader", Holder::Program("wiki".into()));
    assert_eq!(kind(&good, gone), Some(Kind::NotFound));

    let mut w = good.clone();
    w.programs[1].proves_with.clear();
    let says = change(&w, 1, give("reader", digest())).unwrap_err();
    assert_eq!(says.kind(), Some(Kind::Precondition));
    assert!(says.to_string().contains("connect it anew"), "{says}");
    for reads in [Some(2), None] {
        let mut w = good.clone();
        w.programs[0].heard = reads.map(heard);
        assert!(!w.programs[0].takes_programs());
        let c = give("reader", digest());
        assert_eq!(kind(&w, c), Some(Kind::Precondition), "{reads:?}");
    }

    // A rule names people and groups.
    let mut named = sentence(from(&[]));
    named.who = Whom::These([digest()].into());
    assert_eq!(kind(&good, new_rule(named)), Some(Kind::Invalid));
}

/// The third format, letter by letter, and that nobody else notices.
#[test]
fn a_bundle() {
    let seven = At {
        epoch: 4,
        version: 7,
    };
    let mut before = with_digest(world());
    before.programs[0].access.groups.clear();
    let empty = Bundle::of(&before, &before.programs[0], at(0)).unwrap();
    let audience = r#","audience":"https://id.example.org/programs/notes""#;
    let first = empty.text(seven, 1, ISSUER);
    let second = empty.text(seven, 2, ISSUER);
    let third = |programs: &str| {
        let text = second.replace(r#""format":2"#, r#""format":3"#);
        let text = text.strip_suffix('}').unwrap();
        format!(r#"{text}{audience},"programs":{programs}}}"#)
    };
    assert_eq!(empty.text(seven, 3, ISSUER), third("{}"));
    assert_eq!(empty.text(seven, 9, ISSUER), third("{}"));

    let until = Give {
        program: "notes".into(),
        role: role("reader"),
        to: digest(),
        until: Some(at(1)),
        why: "for the summary".into(),
    };
    let mut w = change(&before, 1, Change::Give(until)).unwrap();
    w.programs[1].proves_with = vec![point(2), point(1)];
    let bundle = Bundle::of(&w, &w.programs[0], at(0)).unwrap();
    let id = Uuid::from_u128(1);
    let programs = format!(
        r#"{{"digest":{{"name":"Digest",
        "keys":[{{"crv":"P-256","kty":"EC","x":"x1","y":"y1"}},
        {{"crv":"P-256","kty":"EC","x":"x2","y":"y2"}}],
        "roles":[{{"id":"{id}","role":"reader","until":1800086400}}]}}}}"#
    );
    let programs: String = programs.lines().map(str::trim_start).collect();
    assert_eq!(bundle.text(seven, 3, ISSUER), third(&programs));
    assert_eq!(bundle.text(seven, 1, ISSUER), first, "as before");
    assert_eq!(bundle.text(seven, 2, ISSUER), second, "as before");
    // Whatever it reads, it is news; and where idp is, is none.
    assert_ne!(bundle.content(), empty.content());
    assert!(!bundle.content().contains("audience"));
    assert!(empty.content().contains(r#""format":1"#));

    // Neither one whose role is over, nor one that cannot prove itself.
    let over = Bundle::of(&w, &w.programs[0], at(1)).unwrap();
    assert_eq!(over.content(), empty.content());
    w.programs[1].proves_with.clear();
    let mute = Bundle::of(&w, &w.programs[0], at(0)).unwrap();
    assert_eq!(mute.content(), empty.content());
}

/// US5.4: the same steps as for a person.
#[test]
fn why_not() {
    let w = change(&with_digest(world()), 1, give("editor", digest())).unwrap();
    let who = Subject::Program(DIGEST.into());
    let nowhere = Circumstances::default();
    let ask = |w: &State, action| {
        let why = w.why(("notes", &who, action), (false, &nowhere), at(0));
        why.unwrap()
    };
    let why = ask(&w, "page.edit");
    let through = Through {
        role: role("editor"),
        to: Some(digest()),
        until: None,
        why: String::new(),
        used_at: None,
    };
    assert!(why.yes);
    assert_eq!(
        why.facts,
        [
            Fact::Fresh(true, Some(at(0))),
            Fact::Known(true),
            Fact::LetIn(vec![digest()]),
            Fact::Has(Some(through.clone())),
        ]
    );
    let why = ask(&w, "people.manage");
    assert_eq!((why.yes, why.facts.last()), (false, Some(&Fact::Has(None))));

    let results = w.results(&who, at(0));
    assert_eq!(results.len(), 1, "not in itself");
    assert_eq!(results[0].program, "notes");
    assert_eq!(results[0].actions, ["page.edit", "page.read"]);
    assert_eq!(results[0].roles, [through], "and none of everyone's");

    let taken = change(&w, 2, Change::Take(Uuid::from_u128(1))).unwrap();
    assert!(taken.results(&who, at(0)).is_empty());
    let why = ask(&taken, "page.edit");
    let last = why.facts.last();
    assert_eq!((why.yes, last), (false, Some(&Fact::LetIn(vec![]))));
    assert_eq!(why.had.len(), 1);

    // Whom Digest shows what it reads there, idp does not know (T64): nobody has
    // got anything in Field Notes by it.
    let words = weigh(&with_digest(world()), &w, at(0)).in_words();
    assert!(words.contains("1 program: page.edit page.read"), "{words}");
}
