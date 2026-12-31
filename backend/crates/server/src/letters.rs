//! Everything idp tells people: finds out which way each of them chose, writes
//! the mail and keeps the entry of the list. Connects the small ports of the
//! modules with the modules `notification` and `mail`.

use std::collections::BTreeMap;
use std::sync::Arc;

use idp_core::account::{
    CODE_LENGTH, INVITATION_LENGTH, LINK_LENGTH, Letter, News, Post, Reader, Site,
};
use idp_core::kernel::{Actor, Duration, Result, TenantId, async_trait};
use idp_core::notification::{Mail, Summary, Ways};
use idp_core::{mail, notification};
use tokio::sync::RwLock;

use crate::news::{day, when, write};
use crate::paper::{Block, Head, House, Paper, Thing};
use crate::sites::Sites;

/// How long a mail about an account is worth sending while the mail server is
/// away.
const NEWS_LENGTH: Duration = Duration::days(3);
/// So many things the mail of the day names; for the others there is the list.
const NAMED: usize = 20;

#[derive(Clone)]
pub struct Letters {
    pub mails: Arc<mail::Service>,
    pub notifications: Arc<notification::Service>,
    pub sites: Sites,
    /// Held by whoever is sending.
    pub sending: Arc<RwLock<()>>,
}

impl Letters {
    /// Sends what is due. It is tried again every minute (`Parts`).
    pub async fn deliver(&self, t: TenantId) {
        let _sending = self.sending.read().await;
        self.send_due(t).await;
    }

    async fn send_due(&self, t: TenantId) {
        match self.mails.deliver(t).await {
            Ok(failed) => {
                for (subject, e) in failed {
                    tracing::error!(error = %e, subject, "a mail was not sent");
                }
            }
            Err(e) => tracing::error!(error = %e, "the waiting mails could not be read"),
        }
    }

    /// Lets a mail wait and sends it in the background: nobody waits for the
    /// mail server, and nobody can tell by the time whether there was a mail.
    async fn post(
        &self,
        t: TenantId,
        to: Vec<String>,
        letter: &mail::Letter,
        length: Duration,
        event: Option<&str>,
    ) -> Result<()> {
        self.mails.post(t, to, letter, length, event).await?;
        let me = self.clone();
        let sending = self.sending.clone().read_owned().await;
        tokio::spawn(async move {
            me.send_due(t).await;
            drop(sending);
        });
        Ok(())
    }

    /// Without the address of the page a mail is still worth sending. Also says
    /// how long news wait for more.
    async fn house(&self, t: TenantId) -> (House, Duration) {
        match self.sites.tenants.by_id(t).await {
            Ok(found) => {
                let quiet = Duration::minutes(found.gather_minutes.into());
                let house = House {
                    origin: Some(self.sites.origin(&found)),
                    name: found.name,
                };
                (house, quiet)
            }
            Err(e) => {
                tracing::error!(error = %e, "a mail goes out without its links");
                let house = House {
                    name: "idp".into(),
                    origin: None,
                };
                (house, Duration::ZERO)
            }
        }
    }

    /// Writes the mail of the day: one to each address that something goes to.
    pub async fn summary(&self, t: TenantId, to: &Reader, s: &Summary) -> Result<()> {
        let mut by_address: BTreeMap<&str, Vec<&notification::Entry>> = BTreeMap::new();
        for (address, e) in &s.entries {
            by_address.entry(to.at(*address)).or_default().push(e);
        }
        if self.mails.mailer.is_none() {
            return Ok(());
        }
        let (house, _) = self.house(t).await;
        for (address, all) in by_address {
            let letter = summary(&all, day(s.until)).letter(&house);
            let event = format!("day {} {}", to.account, s.until.unix_timestamp());
            let to = vec![address.to_owned()];
            let posted = self.post(t, to, &letter, NEWS_LENGTH, Some(&event));
            posted.await?;
        }
        Ok(())
    }

    /// Drops what is over, in the list and in the outbox.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.notifications.tidy(t).await?;
        self.mails.tidy(t).await
    }

    /// Waits for what is on its way before a process ends: one that ends in the
    /// middle of a mail keeps the turn, and nobody else sends for a minute. No
    /// longer than `most`, since the mail server may be away.
    pub async fn sent(&self, most: std::time::Duration) {
        if tokio::time::timeout(most, self.sending.write())
            .await
            .is_err()
        {
            tracing::warn!("the mail server takes long; what waits goes out by itself in a minute");
        }
    }
}

/// The mail of the day.
fn summary(all: &[&notification::Entry], day: String) -> Paper {
    let title = match all.len() {
        1 => "One thing since yesterday".to_owned(),
        n => format!("{n} things since yesterday"),
    };
    let things = all.iter().take(NAMED).map(|e| Thing {
        title: e.title.clone(),
        text: e.text.clone(),
        at: when(e.at),
    });
    let mut blocks = vec![Block::Things(things.collect())];
    if let Some(more @ 1..) = all.len().checked_sub(NAMED) {
        blocks.push(Block::Quiet(format!("And {more} more in idp.")));
    }
    let list = "/notifications".to_owned();
    blocks.push(Block::Button("See them in idp", list));
    blocks.push(Block::Quiet(
        "If one of these was not you, end it under Account and tell your administrator.".into(),
    ));
    Paper {
        subject: title.clone(),
        head: Head::Title(title, day),
        blocks,
        foot: "You get one mail a day for this.".into(),
        choose: true,
    }
}

/// Several changes in one mail. What happened more than once in a row stands
/// below one title.
fn several(all: &[mail::Thing]) -> Paper {
    let title = format!("{} changes to your account", all.len());
    let mut things: Vec<Thing> = vec![];
    for t in all {
        match things.last_mut().filter(|last| last.title == t.title) {
            Some(last) => {
                last.text = format!("{}\n{}", last.text, t.text);
                last.at = when(t.at);
            }
            None => things.push(Thing {
                title: t.title.clone(),
                text: t.text.clone(),
                at: when(t.at),
            }),
        }
    }
    let not_you = "Sign out all other browsers under Account, remove what you do not know there, and tell your \
                   administrator.";
    Paper {
        subject: title.clone(),
        head: Head::Title(title, String::new()),
        blocks: vec![
            Block::Things(things),
            Block::Button("Open your account", "/account".into()),
            Block::Warn("Was one of these not you?", not_you.into()),
        ],
        foot: "What is changed within a few minutes comes in one mail. What guards your account always comes."
            .into(),
        choose: true,
    }
}

#[async_trait]
impl Post for Letters {
    async fn tell(&self, t: TenantId, to: Reader, news: News) {
        let sheet = write(&news);
        let who = Actor {
            tenant: t,
            id: to.account,
        };
        let ways = self.notifications.ways(who).await.unwrap_or_else(|e| {
            tracing::error!(error = %e, "nobody knows what they chose");
            Ways::default()
        });
        let way = ways.way(sheet.kind());
        // Each for itself: if one fails, the other one still tells it.
        if let Err(e) = self.notifications.keep(who, &sheet.entry(), way).await {
            tracing::error!(error = %e, "news is missing in a list");
        }
        if way.mail != Mail::AtOnce || self.mails.mailer.is_none() {
            return;
        }
        let to = match news.is_for_every_address() {
            true => to.everywhere(),
            false => vec![to.at(way.address).to_owned()],
        };
        let (house, quiet) = self.house(t).await;
        let (event, thing) = (sheet.name().map(str::to_owned), sheet.thing());
        let letter = sheet.paper().letter(&house);
        let posted = if news.may_wait() && !quiet.is_zero() {
            // The addresses are those of this moment: whoever removes one
            // cannot keep it from hearing what was before.
            let write = |all: &[mail::Thing]| match all {
                [_] => letter.clone(),
                all => several(all).letter(&house),
            };
            let wait = (quiet, NEWS_LENGTH);
            self.mails.gather(who, to, &thing, wait, &write).await
        } else {
            self.post(t, to, &letter, NEWS_LENGTH, event.as_deref())
                .await
        };
        if let Err(e) = posted {
            tracing::error!(error = %e, subject = letter.subject, "a mail was not written");
        }
    }

    async fn ready(&self) -> Result<()> {
        self.mails.ready().await
    }

    async fn send(&self, site: &Site, to: &str, letter: Letter) -> Result<()> {
        let (paper, length) = letter_to(&site.name, letter);
        let house = House {
            name: site.name.clone(),
            origin: Some(site.origin.clone()),
        };
        let to = vec![to.to_owned()];
        let letter = paper.letter(&house);
        self.post(site.tenant, to, &letter, length, None).await
    }
}

/// A mail that somebody waits for, and how long it is worth sending.
fn letter_to(name: &str, letter: Letter) -> (Paper, Duration) {
    let ignore = "If you did not ask for it, ignore this mail: nothing has changed.";
    let (subject, head, blocks, length) = match letter {
        Letter::Invitation(link) => (
            format!("Your invitation to {name}"),
            None,
            vec![
                Block::Text(format!("You are invited to open an account at {name}.")),
                Block::Link("Open an account", link),
                Block::Quiet(
                    "The link is for you alone and works for 14 days. If you do not expect this, ignore it: there is \
                     no account until you open one."
                        .into(),
                ),
            ],
            INVITATION_LENGTH,
        ),
        Letter::Code(code) => {
            let code = format!("{} {}", &code[..4], &code[4..]);
            (
                format!("{code} is your code for {name}"),
                Some(Head::Code(code)),
                vec![
                    Block::Text("It works for 10 minutes, on the page where you asked for it.".into()),
                    Block::Quiet(format!(
                        "Nobody at {name} will ever ask you for it. If you did not ask for a code, ignore this mail."
                    )),
                ],
                CODE_LENGTH,
            )
        }
        Letter::WayBack(link) => (
            format!("Your way back to {name}"),
            None,
            vec![
                Block::Text(format!("With this link you set a new password for your account at {name}.")),
                Block::Link("Set a new password", link),
                Block::Quiet(format!("It works once, for an hour. {ignore}")),
            ],
            LINK_LENGTH,
        ),
        Letter::NoWayBack(why) => (
            format!("About your account at {name}"),
            None,
            vec![
                Block::Text(format!(
                    "Somebody asked for a link to set a new password for your account at {name}. There is none: {why}."
                )),
                Block::Quiet("If that was not you, ignore this mail: nothing has changed.".into()),
            ],
            LINK_LENGTH,
        ),
    };
    let head = head.unwrap_or_else(|| Head::Title(subject.clone(), String::new()));
    let paper = Paper {
        subject,
        head,
        blocks,
        foot: String::new(),
        choose: false,
    };
    (paper, length)
}

#[async_trait]
impl crate::mail::rpc::Writer for Letters {
    async fn test_mail(&self, t: TenantId) -> mail::Letter {
        let paper = Paper {
            subject: "Test mail".into(),
            head: Head::Title("Mail works".into(), String::new()),
            blocks: vec![
                Block::Text("This mail shows that mail works.".into()),
                Block::Quiet(
                    "All mails of idp look like this one, light or dark as the mail program is."
                        .into(),
                ),
                Block::Button("Open Administration, Settings", "/admin/settings".into()),
            ],
            foot: String::new(),
            choose: false,
        };
        paper.letter(&self.house(t).await.0)
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::Time;

    use super::*;

    #[test]
    fn several_changes_read_as_one_mail() {
        let thing = |title: &str, text: &str, minute| mail::Thing {
            title: title.into(),
            text: text.into(),
            at: Time::UNIX_EPOCH + Duration::minutes(minute),
        };
        let known = "A program knows you by another address";
        let all = [
            thing("A passkey was added", "\"Phone\"", 0),
            thing(known, "Digest knows you by ada@example.org.", 1),
            thing(known, "Field Notes knows you by ada@example.org.", 2),
        ];
        let house = House {
            name: "Example".into(),
            origin: Some("https://id.example.org".into()),
        };
        let letter = several(&all).letter(&house);
        assert_eq!(letter.subject, "3 changes to your account");
        for part in [&letter.text, &letter.html] {
            assert_eq!(part.matches(known).count(), 1, "one title for both");
            for word in [
                "Phone",
                "Digest",
                "Field Notes",
                "00:02 UTC",
                "Was one of these not you?",
            ] {
                assert!(part.contains(word), "{word} in\n{part}");
            }
        }
    }
}
