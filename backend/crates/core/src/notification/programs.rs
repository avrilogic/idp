//! What a person's programs tell them. The settings are the programs' own: they
//! are asked for each time somebody looks, nothing is kept here, and each
//! program decides about a change by its own rules.

use std::sync::Arc;

use super::{Mail, Preset};
use crate::kernel::{Actor, Clock, Error, Kind, Note, Origin, Result, TenantId, Time, async_trait};
use crate::kernel::{Uuid, refusal};

/// A program that somebody uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// Where it is, without a path; None: idp does not know.
    pub home: Option<String>,
    /// Whether it can be asked about what it tells people, if it is there.
    pub can_be_asked: bool,
    /// Whether it follows another address (`addresses.rs` of accounts).
    pub takes_address: bool,
    /// The one that was chosen for it; None: the primary one.
    pub address: Option<Uuid>,
}

/// What somebody wants of a program.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// To see how its news come.
    Ways,
    Preset(Preset),
    Way {
        kind: String,
        listed: bool,
        mail: Mail,
    },
    /// Whether their devices show one kind.
    Push {
        kind: String,
        push: bool,
    },
}

impl Ask {
    /// For the log; None: nothing changes.
    fn words(&self) -> Option<String> {
        match self {
            Ask::Ways => None,
            Ask::Preset(p) => Some(p.word().to_owned()),
            Ask::Way { kind, listed, mail } => {
                let listed = if *listed { "listed" } else { "not listed" };
                Some(format!(
                    "{}: {listed}, mail {}",
                    line(kind, 60),
                    mail.word()
                ))
            }
            Ask::Push { kind, push } => {
                let push = if *push { "on" } else { "not on" };
                Some(format!("{}: {push} devices", line(kind, 60)))
            }
        }
    }
}

/// What a program says to that.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Ways(ProgramWays),
    /// Nobody there belongs to this account.
    NoAccount,
    /// Its rules do not allow this choice; why, in its own words.
    NotAllowed(String),
    /// It is not there, says nothing in time, or something is broken.
    Away,
}

/// How the news of a program come.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramWays {
    pub preset: Preset,
    pub ways: Vec<ProgramWay>,
    /// What always comes, in words.
    pub always: Vec<String>,
    pub without_mail: bool,
    /// Its own page for all this, as a path; empty: none.
    pub page: String,
    /// It can show news on phones and browsers, and they signed up so many. None: it
    /// has nothing like that.
    pub devices: Option<u32>,
}

/// How one kind of news of a program comes.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramWay {
    pub kind: String,
    pub name: String,
    pub text: String,
    pub heading: String,
    pub listed: bool,
    pub mail: Mail,
    /// What there is to choose from.
    pub mails: Vec<Mail>,
    /// Their devices show it.
    pub push: bool,
}

const MOST_KINDS: usize = 40;
const MOST_ALWAYS: usize = 20;
const MOST_DEVICES: u32 = 99;
/// Characters of a name or a heading, and of a sentence.
const NAME: usize = 60;
const SENTENCE: usize = 200;

/// One line of so many characters at most: it stands on a page of ours.
fn line(text: &str, most: usize) -> String {
    let kept = text.chars().filter(|c| !is_trick(*c));
    let kept: String = kept.collect();
    kept.trim().chars().take(most).collect()
}

/// Breaks the line, or turns around what stands beside it.
fn is_trick(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

impl ProgramWays {
    /// A program can say anything. This is what we show of it (T66).
    fn checked(self) -> ProgramWays {
        let has_devices = self.devices.is_some();
        let way = |w: ProgramWay| {
            let (kind, name) = (line(&w.kind, NAME), line(&w.name, NAME));
            // Another name than the one it goes by there could not be chosen.
            let fits = !kind.is_empty() && kind == w.kind && w.mails.contains(&w.mail);
            fits.then(|| ProgramWay {
                name: if name.is_empty() { kind.clone() } else { name },
                kind,
                text: line(&w.text, SENTENCE),
                heading: line(&w.heading, NAME),
                listed: w.listed,
                mail: w.mail,
                mails: w.mails,
                push: w.push && has_devices,
            })
        };
        let always = self.always.iter().map(|a| line(a, SENTENCE));
        let path = self.page.starts_with('/') && !self.page.starts_with("//");
        let path = path && self.page.len() <= SENTENCE && !self.page.contains(['\\', ' ']);
        let path = path && !self.page.chars().any(is_trick);
        ProgramWays {
            preset: self.preset,
            ways: self
                .ways
                .into_iter()
                .filter_map(way)
                .take(MOST_KINDS)
                .collect(),
            always: always.filter(|a| !a.is_empty()).take(MOST_ALWAYS).collect(),
            without_mail: self.without_mail,
            page: if path { self.page } else { String::new() },
            devices: self.devices.map(|n| n.min(MOST_DEVICES)),
        }
    }
}

/// The programs, as far as this needs them.
#[async_trait]
pub trait Programs: Send + Sync {
    /// Those that somebody uses and may use, by name.
    async fn used_by(&self, who: Actor) -> Result<Vec<Program>>;
    /// The language that they read, if they said so.
    async fn language(&self, who: Actor) -> Result<Option<String>>;
    /// Remembers that a program was there, and whether it can be asked.
    async fn heard(&self, t: TenantId, program: &str, can: bool, now: Time) -> Result<()>;
    async fn log(&self, t: TenantId, note: &Note) -> Result<()>;
}

/// Asks programs over the channels that they keep open.
#[async_trait]
pub trait Asks: Send + Sync {
    fn is_there(&self, t: TenantId, program: &str) -> bool;
    /// Asks about one account, whose person reads this language. It waits a few
    /// seconds at most.
    async fn ask(
        &self,
        program: (TenantId, &str),
        about: (Uuid, Option<&str>),
        ask: &Ask,
    ) -> Answer;
}

pub struct InPrograms {
    pub programs: Arc<dyn Programs>,
    pub asks: Arc<dyn Asks>,
    pub now: Clock,
}

impl InPrograms {
    /// The programs that somebody uses, and whether each is there now.
    pub async fn all(&self, who: Actor) -> Result<Vec<(Program, bool)>> {
        let all = self.programs.used_by(who).await?.into_iter();
        let there = |p: Program| {
            let there = self.asks.is_there(who.tenant, &p.id);
            (p, there)
        };
        Ok(all.map(there).collect())
    }

    /// Asks a program something, or changes something there. Returns how its news
    /// come now.
    pub async fn ask(
        &self,
        who: Actor,
        by: &Origin,
        program: &str,
        ask: &Ask,
    ) -> Result<(Program, ProgramWays)> {
        let all = self.programs.used_by(who).await?;
        // A program hears of nobody who does not use it.
        let found = all.into_iter().find(|p| p.id == program);
        let program = found
            .ok_or_else(|| refusal(Kind::NotFound, "you do not use a program with this name"))?;
        if !program.can_be_asked {
            let text = "this program has settings of its own only";
            return Err(refusal(Kind::Precondition, text));
        }
        let language = self.programs.language(who).await?;
        let about = (who.id, language.as_deref());
        match self.asks.ask((who.tenant, &program.id), about, ask).await {
            Answer::Ways(ways) => {
                if let Some(words) = ask.words() {
                    let action = "notifications.choose_in_program";
                    let mut note = by.note((self.now)(), action, "client", &program.id);
                    note.after = Some(words);
                    self.programs.log(who.tenant, &note).await?;
                }
                Ok((program, ways.checked()))
            }
            Answer::NoAccount => Err(refusal(
                Kind::NotFound,
                format!("you have no account in {} yet", program.name),
            )),
            Answer::NotAllowed(why) => Err(not_allowed(&why)),
            Answer::Away => Err(refusal(
                Kind::Away,
                format!("{} is not reached at the moment", program.name),
            )),
        }
    }

    /// Remembers what a program can be asked.
    pub async fn heard(&self, t: TenantId, program: &str, can: bool) -> Result<()> {
        self.programs.heard(t, program, can, (self.now)()).await
    }
}

fn not_allowed(why: &str) -> Error {
    let why = line(why, SENTENCE);
    let why = if why.is_empty() {
        "the program does not allow this".to_owned()
    } else {
        why
    };
    refusal(Kind::Precondition, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(kind: &str, name: &str, mail: Mail) -> ProgramWay {
        ProgramWay {
            kind: kind.into(),
            name: name.into(),
            text: String::new(),
            heading: String::new(),
            listed: true,
            mail,
            mails: vec![Mail::AtOnce, Mail::Daily],
            push: true,
        }
    }

    /// T66: a program that lies puts nothing on our page but short lines of text.
    #[test]
    fn what_a_program_says_is_cut_to_what_we_show() {
        let long = "x".repeat(1000);
        let said = ProgramWays {
            preset: Preset::Own,
            ways: vec![
                way("comments", "Com\nments\u{202e}", Mail::Daily),
                way("orders", "", Mail::AtOnce),
                way("never", "Not to choose", Mail::Never),
                way("", "Nameless", Mail::Daily),
                way("two\nlines", "Odd", Mail::Daily),
                way("long", &long, Mail::Daily),
            ],
            always: vec!["Your password changes".into(), " \n".into(), long.clone()],
            without_mail: false,
            page: "/account/notifications".into(),
            devices: None,
        };
        let shown = said.clone().checked();
        let names: Vec<_> = shown.ways.iter().map(|w| (&*w.kind, &*w.name)).collect();
        let cut = "x".repeat(NAME);
        let expected = [
            ("comments", "Comments"),
            ("orders", "orders"),
            ("long", &cut),
        ];
        assert_eq!(names, expected);
        assert_eq!(shown.always.len(), 2);
        assert_eq!(shown.always[1].len(), SENTENCE);
        assert_eq!(shown.page, "/account/notifications");
        let push = |s: &ProgramWays| s.ways.iter().any(|w| w.push);
        assert!(!push(&shown), "it has no devices");
        let devices = Some(u32::MAX);
        let shown = ProgramWays {
            devices,
            ..said.clone()
        }
        .checked();
        assert_eq!((push(&shown), shown.devices), (true, Some(99)));

        for page in [
            "//evil.test",
            "https://evil.test",
            "/\\evil.test",
            "javascript:1",
            "/a b",
        ] {
            let page = page.to_owned();
            let shown = ProgramWays {
                page,
                ..said.clone()
            }
            .checked();
            assert_eq!(shown.page, "");
        }
        let many = ProgramWays {
            ways: vec![way("comments", "", Mail::Daily); 1000],
            always: vec!["x".into(); 1000],
            ..said
        };
        let shown = many.checked();
        assert_eq!(
            (shown.ways.len(), shown.always.len()),
            (MOST_KINDS, MOST_ALWAYS)
        );
    }

    #[test]
    fn what_the_log_says() {
        let way = Ask::Way {
            kind: "comments".into(),
            listed: false,
            mail: Mail::Never,
        };
        assert_eq!(way.words().unwrap(), "comments: not listed, mail never");
        let push = |push| Ask::Push {
            kind: "comments".into(),
            push,
        };
        assert_eq!(push(true).words().unwrap(), "comments: on devices");
        assert_eq!(push(false).words().unwrap(), "comments: not on devices");
        assert_eq!(Ask::Preset(Preset::Quiet).words().unwrap(), "quiet");
        assert_eq!(Ask::Ways.words(), None, "nobody changed anything");
    }
}
