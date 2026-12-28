//! What people have to say about idp: a bug, an idea, a question. It goes to
//! the operator's inbox, and the answers come back by mail. idp keeps nothing
//! of what they write (docu/reports.md).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::kernel::{Actor, Clock, Duration, Kind, Result, Time, Uuid, async_trait, refusal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Bug,
    Idea,
    Question,
}

/// What a person writes, and what the page adds if they agree.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Makes a retry of the same report safe.
    pub request: Uuid,
    pub sort: Sort,
    pub title: String,
    pub text: String,
    /// Where it happened: the page, and what the browser calls itself.
    pub page: String,
    pub browser: String,
    /// PNG, JPEG or WebP; empty if there is none.
    pub picture: Vec<u8>,
}

// Beyond a limit a report is refused and not cut, so that the person sees
// what would be missing.
const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 10_000;
const MAX_DETAIL: usize = 500;
/// So that a report fits into one call.
pub const MAX_PICTURE: usize = 600 * 1024;

/// Reports of one person.
const PER_HOUR: usize = 10;
const HOUR: Duration = Duration::hours(1);

/// Older answers stay where they are: after a restored backup they would all
/// go out once more.
const WORTH_TELLING: Duration = Duration::days(3);

/// News about a report.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// Where to go on reading.
    pub cursor: i64,
    pub number: i32,
    /// Who reported, if that can still be read.
    pub to: Option<Actor>,
    /// Empty if nobody wrote something, only the state is another one.
    pub text: String,
    pub at: Time,
}

/// Where the reports go.
#[async_trait]
pub trait Inbox: Send + Sync {
    /// Returns the number of the report.
    async fn submit(&self, from: Actor, report: &Report) -> Result<i32>;
    /// What came after the cursor, oldest first.
    async fn answers(&self, after: i64) -> Result<Vec<Answer>>;
}

/// Remembers how far the answers are read.
#[async_trait]
pub trait Store: Send + Sync {
    async fn read_until(&self) -> Result<i64>;
    async fn set_read_until(&self, cursor: i64) -> Result<()>;
}

/// Writes to the person who reported.
#[async_trait]
pub trait Post: Send + Sync {
    async fn answer(&self, to: Actor, a: &Answer) -> Result<()>;
}

pub struct Service {
    /// None if the operator has none.
    pub inbox: Option<Arc<dyn Inbox>>,
    pub store: Arc<dyn Store>,
    /// None if no mail can go out. The answers then stay in the inbox.
    pub post: Option<Arc<dyn Post>>,
    pub now: Clock,
    /// When people reported something within the last hour.
    pub lately: Mutex<HashMap<Uuid, Vec<Time>>>,
}

impl Service {
    /// Passes a report on and returns its number.
    pub async fn submit(&self, from: Actor, report: Report) -> Result<i32> {
        let Some(inbox) = &self.inbox else {
            return Err(refusal(
                Kind::Precondition,
                "nothing can be reported here: no inbox is set",
            ));
        };
        let report = report.checked()?;
        if !self.count(from.id) {
            return Err(refusal(
                Kind::Exhausted,
                format!("these are many reports: at most {PER_HOUR} an hour, try again later"),
            ));
        }
        inbox.submit(from, &report).await
    }

    /// Counts one more report, unless there are too many already.
    fn count(&self, who: Uuid) -> bool {
        let now = (self.now)();
        let mut lately = self.lately.lock().expect("nobody panics here");
        lately.retain(|_, times| {
            times.retain(|t| *t > now - HOUR);
            !times.is_empty()
        });
        let own = lately.entry(who).or_default();
        let fine = own.len() < PER_HOUR;
        if fine {
            own.push(now);
        }
        fine
    }

    /// Sends the answers since the last time to those who reported.
    pub async fn deliver(&self) -> Result<()> {
        let (Some(inbox), Some(post)) = (&self.inbox, &self.post) else {
            return Ok(());
        };
        let oldest = (self.now)() - WORTH_TELLING;
        for mut a in inbox.answers(self.store.read_until().await?).await? {
            a.text = a.text.trim().to_owned();
            if let Some(to) = a.to
                && !a.text.is_empty()
                && a.at > oldest
            {
                post.answer(to, &a).await?;
            }
            self.store.set_read_until(a.cursor).await?;
        }
        Ok(())
    }
}

impl Report {
    /// Without spaces around it, and within the limits.
    fn checked(mut self) -> Result<Report> {
        self.title = checked("the title", &self.title, MAX_TITLE, false)?;
        self.text = checked("the description", &self.text, MAX_TEXT, true)?;
        for (name, value) in [("the title", &self.title), ("the description", &self.text)] {
            if value.is_empty() {
                return Err(refusal(Kind::Invalid, format!("{name} is missing")));
            }
        }
        self.browser = checked("the browser", &self.browser, MAX_DETAIL, false)?;
        self.page = checked("the page", &self.page, MAX_DETAIL, false)?;
        // Links to idp carry what opens them there (T60).
        if self.page.contains(['?', '#']) {
            return Err(refusal(
                Kind::Invalid,
                "the page is a path, without what follows a question mark",
            ));
        }
        if self.picture.len() > MAX_PICTURE {
            let most = MAX_PICTURE / 1024;
            return Err(refusal(
                Kind::Invalid,
                format!("the picture must have at most {most} KB"),
            ));
        }
        if !self.picture.is_empty() && !is_picture(&self.picture) {
            return Err(refusal(
                Kind::Invalid,
                "the picture must be a PNG, JPEG or WebP",
            ));
        }
        Ok(self)
    }
}

fn checked(name: &str, value: &str, most: usize, lines: bool) -> Result<String> {
    let value = value.replace("\r\n", "\n");
    let value = value.trim();
    if value.chars().count() > most {
        return Err(refusal(
            Kind::Invalid,
            format!("{name} must have at most {most} characters"),
        ));
    }
    if value
        .chars()
        .any(|c| c.is_control() && !(lines && matches!(c, '\n' | '\t')))
    {
        return Err(refusal(
            Kind::Invalid,
            format!("{name} has characters that do not belong there"),
        ));
    }
    Ok(value.to_owned())
}

fn is_picture(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(b"\xff\xd8\xff")
        || (b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            request: Uuid::from_u128(1),
            sort: Sort::Bug,
            title: " A title ".into(),
            text: "One\r\nTwo\tthree".into(),
            page: "/account".into(),
            browser: "Browser 1".into(),
            picture: vec![],
        }
    }

    #[test]
    fn what_may_be_reported() {
        let fine = report().checked().unwrap();
        assert_eq!(
            (fine.title.as_str(), fine.text.as_str()),
            ("A title", "One\nTwo\tthree")
        );
        type Change = fn(&mut Report);
        let bad: [(&str, Change); 9] = [
            ("no title", |r| r.title = "  ".into()),
            ("no text", |r| r.text = "\n".into()),
            ("a long title", |r| r.title = "ä".repeat(201)),
            ("two lines of title", |r| r.title = "a\nb".into()),
            ("a long text", |r| r.text = "ä".repeat(10_001)),
            ("a secret in the address", |r| {
                r.page = "/recover?link=abc".into();
            }),
            ("another one", |r| r.page = "/recover#abc".into()),
            ("a picture that is none", |r| r.picture = b"GIF89a".to_vec()),
            ("a large picture", |r| {
                r.picture = [b"\xff\xd8\xff".to_vec(), vec![0; MAX_PICTURE]].concat();
            }),
        ];
        for (what, change) in bad {
            let mut r = report();
            change(&mut r);
            let refused = r.checked().unwrap_err();
            assert_eq!(refused.kind(), Some(Kind::Invalid), "{what}");
        }
        let mut most = report();
        most.title = "ä".repeat(200);
        most.picture = b"\x89PNG\r\n\x1a\n and more".to_vec();
        assert!(most.checked().is_ok());
    }
}
