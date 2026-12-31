//! Every state against every answer (FR-1301, FR-1306, FR-1307).

use super::witness::Heard;
use super::*;

const LONG: Duration = Duration::minutes(5);

fn standing(term: i64, writer: Number) -> Standing {
    Standing {
        term,
        writer,
        alone: None,
    }
}

fn alone(by_person: bool) -> Standing {
    Standing {
        alone: Some(Alone {
            since: Time::UNIX_EPOCH,
            by_person,
        }),
        ..standing(7, 1)
    }
}

fn said(term: i64, writer: Number, open: bool) -> Option<Said> {
    Some(Said {
        standing: Some(standing(term, writer)),
        open,
        copies: false,
        alone: false,
    })
}

/// The same from one that follows.
fn copy_said(term: i64, writer: Number) -> Option<Said> {
    let all = said(term, writer, false)?;
    Some(Said {
        copies: true,
        ..all
    })
}

fn line(term: i64, writer: Number, alone: bool) -> Watch {
    Watch::Says(Line {
        term,
        writer,
        alone,
        taken: vec![],
    })
}

fn writes(standing: Standing, waits: bool, copy: Copy) -> Base {
    Base::Writes {
        standing,
        waits,
        copy,
    }
}

/// Instance 1 at its start, number 7, its copy is there.
fn first() -> View {
    View {
        me: 1,
        base: writes(standing(7, 1), true, Copy::There),
        open: false,
        unconfirmed: Duration::ZERO,
        other: None,
        gone: Duration::ZERO,
        witness: Watch::None,
        arrived: false,
        lost: false,
        compared: true,
    }
}

/// Instance 2, which copies.
fn second() -> View {
    View {
        me: 2,
        base: Base::Copies {
            standing: standing(7, 1),
            streams: true,
            last: None,
        },
        ..first()
    }
}

#[test]
fn nobody_writes_at_a_start_without_having_asked() {
    let closed = Step::Close(Why::NobodyAnswers);
    let cases = [
        ("nobody answers", None, Watch::None, closed.clone()),
        (
            "and the witness is silent",
            None,
            Watch::Silent,
            closed.clone(),
        ),
        (
            "the copy agrees",
            said(7, 1, false),
            Watch::None,
            Step::Open,
        ),
        (
            "an old one agrees",
            said(6, 2, false),
            Watch::None,
            Step::Open,
        ),
        // It could lie, and the other one had no time to say no.
        (
            "only the witness has answered yet",
            None,
            line(7, 1, false),
            closed.clone(),
        ),
        (
            "the other one writes",
            said(8, 2, true),
            Watch::None,
            Step::Close(Why::Old),
        ),
        (
            "or will",
            said(8, 2, false),
            Watch::None,
            Step::Close(Why::Old),
        ),
        (
            "the witness knows better",
            said(7, 1, false),
            line(8, 2, false),
            Step::Close(Why::Old),
        ),
        // It might have been the writer since; its database would know.
        (
            "the other one has no database",
            Some(Said {
                standing: None,
                open: false,
                copies: false,
                alone: false,
            }),
            Watch::None,
            closed.clone(),
        ),
        ("the witness is behind", None, line(6, 2, false), closed),
    ];
    for (what, other, witness, step) in cases {
        let v = View {
            other,
            witness,
            ..first()
        };
        assert_eq!(next(&v), step, "{what}");
    }
    let v = View {
        witness: line(7, 1, false),
        gone: SILENT,
        ..first()
    };
    assert_eq!(next(&v), Step::Open, "the witness agrees, nobody objects");
    // The word of a person holds until the copy is there again. So the copy has
    // to have the time to say that it is.
    let by_word = |gone| View {
        base: writes(alone(true), false, Copy::Missing),
        gone,
        ..first()
    };
    assert_eq!(next(&by_word(SILENT)), Step::Open);
    let waits = Step::Close(Why::NobodyAnswers);
    assert_eq!(next(&by_word(Duration::ZERO)), waits);
    let v = View {
        base: writes(alone(false), false, Copy::Missing),
        gone: SILENT,
        ..first()
    };
    assert_eq!(
        next(&v),
        Step::Close(Why::NobodyAnswers),
        "by itself is no word"
    );
    let v = View {
        base: writes(Standing::ONE, false, Copy::Missing),
        ..first()
    };
    assert_eq!(next(&v), Step::Close(Why::Unsaid));
}

#[test]
fn whoever_was_handed_over_from_stays_closed() {
    let v = View {
        base: writes(standing(8, 2), true, Copy::Missing),
        ..first()
    };
    assert_eq!(next(&v), Step::Close(Why::Old));
}

#[test]
fn a_writer_without_its_copy() {
    let silent = |seconds, witness| View {
        base: writes(standing(7, 1), true, Copy::Missing),
        open: true,
        unconfirmed: Duration::seconds(seconds),
        witness,
        ..first()
    };
    let ask = Step::Ask(Ask::Is {
        term: 7,
        alone: true,
    });
    let cases = [
        (4, Watch::None, Step::Stay),
        (5, Watch::None, Step::WaitForCopy(false)),
        // With a witness, its word comes first.
        (5, line(7, 1, false), ask),
        (5, line(7, 1, true), Step::WaitForCopy(false)),
        (9, Watch::Silent, Step::Stay),
        (10, Watch::Silent, Step::Close(Why::CannotSave)),
        (5, line(8, 2, true), Step::Close(Why::Old)),
    ];
    for (seconds, witness, step) in cases {
        let v = silent(seconds, witness);
        assert_eq!(next(&v), step, "{seconds} s, {:?}", v.witness);
    }
    // The copy is there, and still nothing can be saved: it is my own disk.
    let v = View {
        base: writes(standing(7, 1), true, Copy::There),
        ..silent(10, line(7, 1, false))
    };
    assert_eq!(next(&v), Step::Close(Why::CannotSave));
    let v = View {
        base: Base::Missing,
        ..silent(9, Watch::None)
    };
    assert_eq!(next(&v), Step::Stay);
    let v = View {
        unconfirmed: Duration::seconds(10),
        ..v
    };
    assert_eq!(next(&v), Step::Close(Why::NoDatabase));
}

#[test]
fn together_again_in_this_order() {
    let open = |base, witness| View {
        base,
        open: true,
        witness,
        ..first()
    };
    let is = |alone| Step::Ask(Ask::Is { term: 7, alone });
    let steps = [
        (
            writes(standing(7, 1), false, Copy::Missing),
            line(7, 1, true),
            Step::NoteAlone,
        ),
        (
            writes(alone(false), false, Copy::Missing),
            line(7, 1, true),
            Step::Stay,
        ),
        (
            writes(alone(false), false, Copy::Behind),
            line(7, 1, true),
            Step::Stay,
        ),
        (
            writes(alone(false), false, Copy::There),
            line(7, 1, true),
            Step::WaitForCopy(true),
        ),
        (
            writes(alone(false), true, Copy::There),
            line(7, 1, true),
            Step::NoteTogether,
        ),
        (
            writes(standing(7, 1), true, Copy::There),
            line(7, 1, true),
            is(false),
        ),
        (
            writes(standing(7, 1), true, Copy::There),
            line(7, 1, false),
            Step::Stay,
        ),
        // After a hand-over the witness hears it from the new writer.
        (
            writes(standing(7, 1), true, Copy::There),
            line(6, 2, false),
            is(false),
        ),
        (
            writes(alone(false), false, Copy::Missing),
            line(6, 2, false),
            is(true),
        ),
    ];
    for (base, witness, step) in steps {
        let v = open(base, witness);
        assert_eq!(next(&v), step, "{v:?}");
    }
}

#[test]
fn a_copy_becomes_the_writer() {
    let handed = Base::Copies {
        standing: standing(8, 2),
        streams: false,
        last: None,
    };
    let v = |arrived, other, witness| View {
        base: handed.clone(),
        arrived,
        other,
        witness,
        ..second()
    };
    let raise = Step::Raise(standing(8, 2));
    assert_eq!(next(&v(true, None, Watch::None)), raise, "it saw it arrive");
    assert_eq!(next(&v(false, said(8, 2, false), Watch::None)), raise);
    assert_eq!(
        next(&v(false, None, Watch::None)),
        Step::Close(Why::NobodyAnswers),
        "started later: somebody may have taken it back since"
    );
    assert_eq!(
        next(&v(true, said(9, 1, true), Watch::None)),
        Step::Close(Why::Old)
    );

    let gone = |gone, witness| View {
        gone,
        witness,
        ..second()
    };
    let ask = Step::Ask(Ask::TakeOver { term: 7 });
    let copies = Step::Close(Why::Copy);
    let copies2 = copies.clone();
    let cases = [
        (Duration::seconds(19), line(7, 1, false), copies.clone()),
        (GONE, line(7, 1, false), ask),
        (LONG, line(7, 1, true), copies.clone()),
        // A witness from an old copy, or one that lies about the number.
        (LONG, line(6, 1, false), copies.clone()),
        (LONG, Watch::Silent, copies.clone()),
        (LONG, Watch::None, copies),
        // It has said yes, and I died before I did it.
        (GONE, line(8, 2, true), Step::Raise(standing(8, 2))),
        (Duration::seconds(19), line(8, 2, true), copies2),
    ];
    for (since, witness, step) in cases {
        let v = gone(since, witness);
        assert_eq!(next(&v), step, "{v:?}");
    }
    let raised = View {
        base: writes(standing(7, 1), false, Copy::Missing),
        witness: line(8, 2, true),
        gone: GONE,
        ..second()
    };
    assert_eq!(next(&raised), Step::Record(standing(8, 2)));
}

/// T52: by that alone it can only refuse.
#[test]
fn a_witness_that_lies_makes_nobody_the_writer() {
    let raise = Step::Raise(standing(8, 2));
    let went_on = |said: Option<Said>| {
        let said = said?;
        Some(Said {
            alone: true,
            ..said
        })
    };
    let cases = [
        ("the writer works", said(7, 1, true), false),
        ("it does not at the moment", said(7, 1, false), true),
        ("it has gone on alone", went_on(said(7, 1, false)), false),
        ("it has a higher number", said(9, 1, false), false),
        // A hand-over whose last change did not get here.
        ("it has made me the writer", said(8, 2, false), true),
        ("it follows me, so I was it already", copy_said(8, 2), false),
    ];
    for (what, other, yes) in cases {
        let v = View {
            other,
            gone: LONG,
            witness: line(8, 2, true),
            ..second()
        };
        assert_eq!(next(&v) == raise, yes, "{what}: {:?}", next(&v));
    }
    // The one that writes, too, does not believe that it is another one.
    let old = |other| View {
        other,
        gone: LONG,
        witness: line(9, 1, true),
        ..first()
    };
    assert_eq!(next(&old(said(8, 2, true))), Step::Close(Why::Old));
    assert_eq!(next(&old(copy_said(9, 1))), Step::Close(Why::Old));
}

/// T55: an old snapshot of the machine that writes, with the right number.
#[test]
fn an_old_state_of_the_writer_stays_closed() {
    for witness in [Watch::None, line(7, 1, false), line(9, 1, false)] {
        for open in [false, true] {
            let v = View {
                open,
                lost: true,
                other: copy_said(7, 1),
                witness: witness.clone(),
                ..first()
            };
            assert_eq!(next(&v), Step::Close(Why::Lost), "{v:?}");
        }
    }
    // It is not known yet: the copy has answered while this one was looking, or
    // does not reach its own database. Then neither its yes counts nor that of
    // the witness, and the witness hears nothing of going on alone.
    let no_database = Said {
        standing: None,
        open: false,
        copies: false,
        alone: false,
    };
    for other in [copy_said(7, 1), Some(no_database)] {
        for witness in [Watch::None, line(7, 1, false)] {
            for own in [standing(7, 1), alone(true)] {
                let v = View {
                    base: writes(own.clone(), own.alone.is_none(), Copy::Missing),
                    other: other.clone(),
                    witness: witness.clone(),
                    compared: false,
                    ..first()
                };
                assert_eq!(next(&v), Step::Close(Why::NobodyAnswers), "{v:?}");
            }
        }
    }
    // Older than that: the number says it.
    let v = View {
        other: copy_said(9, 1),
        witness: line(9, 1, false),
        ..first()
    };
    assert_eq!(next(&v), Step::Close(Why::Old));
}

#[test]
fn the_witness_answers_whoever_comes_first() {
    let now = Time::UNIX_EPOCH + Duration::days(9);
    let Watch::Says(l) = line(7, 1, false) else {
        unreachable!()
    };
    let quiet = Heard {
        writer: Some(witness::QUIET),
    };
    let take = Ask::TakeOver { term: 7 };
    let taken = l.answer(2, take, quiet, now).unwrap();
    assert_eq!((taken.term, taken.writer, taken.alone), (8, 2, true));
    let alone = Ask::Is {
        term: 7,
        alone: true,
    };
    assert_eq!(taken.answer(1, alone, quiet, now), Err(Refused::TooLate));

    let went_on = l.answer(1, alone, quiet, now).unwrap();
    assert_eq!(went_on.answer(2, take, quiet, now), Err(Refused::Alone));

    let heard = |writer| Heard { writer };
    let moment = heard(Some(Duration::seconds(14)));
    assert_eq!(l.answer(2, take, moment, now), Err(Refused::Heard));
    assert_eq!(l.answer(2, take, heard(None), now), Err(Refused::Unsure));
    assert_eq!(l.answer(1, take, quiet, now), Err(Refused::TooLate));
    let old = Ask::TakeOver { term: 6 };
    assert_eq!(l.answer(2, old, quiet, now), Err(Refused::TooLate));

    // One in ten minutes, three in a day.
    let after = |ago: &[Duration]| Line {
        taken: ago.iter().map(|a| now - *a).collect(),
        ..l.clone()
    };
    let (hour, day) = (Duration::HOUR, Duration::DAY);
    for (ago, fine) in [
        (vec![Duration::minutes(9)], false),
        (vec![Duration::minutes(10)], true),
        (vec![hour * 3, hour * 2, hour], false),
        (vec![day, hour * 2, hour], true),
    ] {
        let got = after(&ago).answer(2, take, quiet, now);
        assert_eq!(got.is_ok(), fine, "{ago:?}");
    }
    assert_eq!(
        Line::NEW.answer(2, Ask::TakeOver { term: 0 }, quiet, now),
        Err(Refused::Alone)
    );
}

#[test]
fn a_number_belongs_to_one_of_them() {
    let now = Time::UNIX_EPOCH + Duration::days(9);
    for (term, seen, writer, next) in [
        (0, 0, 1, 1),
        (0, 0, 2, 2),
        (7, 0, 2, 8),
        (7, 0, 1, 9),
        (7, 9, 2, 10),
    ] {
        assert_eq!(standing(term, 1).next(seen, writer).term, next);
    }
    let first = standing(7, 1).by_word(0, 2, now);
    let later = standing(7, 1).by_word(0, 1, now + Duration::minutes(1));
    assert!(later.term > first.term && first.term % 2 == 0 && later.term % 2 == 1);
    // It was alone in between, or was restored: the numbers before are lower.
    let anew = Standing::ONE.by_word(0, 1, now + Duration::minutes(2));
    assert!(anew.term > later.term);
}
