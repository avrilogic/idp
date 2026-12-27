//! What the commands print.

use std::fmt::Write;

use idp_core::kernel::Time;

use super::peer::State;

/// "12:03 UTC, 4 minutes ago".
fn since(at: i64, now: Time) -> String {
    let Ok(at) = Time::from_unix_timestamp(at) else {
        return "an unknown time".to_owned();
    };
    let ago = (now - at).whole_seconds().max(0);
    let ago = match ago {
        0..120 => format!("{ago} s"),
        120..7200 => format!("{} minutes", ago / 60),
        7200..172_800 => format!("{} hours", ago / 3600),
        _ => format!("{} days", ago / 86400),
    };
    let (date, h, m) = (at.date(), at.hour(), at.minute());
    format!("{date} {h:02}:{m:02} UTC, {ago} ago")
}

fn one(s: &State, now: Time) -> String {
    let mut text = format!("instance {} ({})\n", s.instance, s.version);
    let mut line = |t: String| {
        let _ = writeln!(text, "  {t}");
    };
    if s.open {
        line(format!("writes, number {}", s.term.unwrap_or(0)));
        match (s.alone_since, s.copy_there) {
            (Some(at), _) => line(format!("alone since {}", since(at, now))),
            (None, true) => line("a change counts when the other one has it".to_owned()),
            (None, false) => line("the other one is a moment behind".to_owned()),
        }
        return text;
    }
    line(s.closed.clone());
    if let Some(at) = s.last {
        line(format!("last change here: {}", since(at, now)));
    }
    if let Some(why) = &s.unfit {
        line(format!("could not take over: {why}"));
    }
    text
}

pub fn status(s: &State, now: Time) -> String {
    let mut text = one(s, now);
    match &s.other {
        Some(other) => text += &one(other, now),
        None => {
            let _ = writeln!(
                text,
                "instance {}\n  does not answer",
                3 - s.instance.clamp(1, 2)
            );
        }
    }
    if let Some(witness) = &s.witness {
        let _ = writeln!(text, "witness\n  {witness}");
    }
    text
}

/// This one and the other one, for scripts: `follows writes`.
pub fn short(s: &State) -> String {
    let word = |s: &State| match (s.open, s.streams) {
        (true, _) => "writes",
        (false, true) => "follows",
        (false, false) => "closed",
    };
    let other = s.other.as_deref().map_or("silent", word);
    format!("{} {other}", word(s))
}

/// What somebody has to know before a copy takes over by their word.
pub fn age(s: &State, now: Time) -> String {
    let last = s.last.map_or("unknown".to_owned(), |at| since(at, now));
    format!(
        "The last change that is here was made {last}.\n\
         If the other instance went on alone after that, what was changed there is lost, also a suspended account \
         or a right that was taken away. If it still runs, two write at once: switch it off first, and do not \
         switch it on again before follow.sh has made it a copy."
    )
}
