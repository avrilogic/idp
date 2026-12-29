//! What people are told: a list in idp and mails, as each of them chose
//! (docu/notifications.md). This module knows no mail and no address: the
//! wiring asks it which way something goes, writes the mail and keeps the entry.

mod programs;
mod ways;

use std::sync::Arc;

use crate::kernel::{
    Actor, Clock, Duration, Ids, Note, Origin, Result, TenantId, Time, Uuid, async_trait,
};

pub use programs::{Answer, Ask, Asks, InPrograms, Program, ProgramWay, ProgramWays, Programs};
pub use ways::{Kind, Mail, Preset, Way, Ways};

/// What there is to tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    pub kind: Kind,
    /// Its name, if several processes may notice it: it is kept once.
    pub event: Option<String>,
    pub title: String,
    /// One sentence.
    pub text: String,
    /// The page that it is about, as a path.
    pub target: String,
}

/// One line of somebody's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub tenant: TenantId,
    pub id: Uuid,
    pub account: Uuid,
    pub kind: Kind,
    /// The hash of its event.
    pub event: Option<Vec<u8>>,
    pub title: String,
    pub text: String,
    pub target: String,
    pub at: Time,
    /// Whether it is in the list, or only waits for the mail of the day.
    pub listed: bool,
    pub read_at: Option<Time>,
    /// The mail of the day has yet to tell it.
    pub daily: bool,
}

/// Something that stays on top of the list until it has an answer. It is asked
/// for where it waits, so nobody has to say here that it is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    /// Its number where it waits.
    pub id: Uuid,
    pub kind: Kind,
    pub title: String,
    pub text: String,
    pub target: String,
    pub at: Time,
}

/// Which entries somebody looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub only_new: bool,
    /// Those about administration, or the others; None: all.
    pub administration: Option<bool>,
}

/// What the mail of the day tells one person.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub account: Uuid,
    /// The hour that it is for. It tells what happened before.
    pub until: Time,
    /// The oldest first, each with the address that was chosen for its kind.
    pub entries: Vec<(Option<Uuid>, Entry)>,
}

/// Keeps the entries, and what people chose. What belongs to another tenant is
/// not there.
#[async_trait]
pub trait Store: Send + Sync {
    async fn ways(&self, who: Actor) -> Result<Option<Ways>>;
    async fn save_ways(&self, who: Actor, ways: &Ways, note: &Note) -> Result<()>;
    /// Adds an entry, unless its event is there already.
    async fn keep(&self, e: &Entry) -> Result<()>;
    /// The listed ones of these kinds, the newest first, and only those before
    /// this one.
    async fn entries(
        &self,
        who: Actor,
        kinds: &[Kind],
        only_new: bool,
        before: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<Entry>>;
    /// How many of the listed ones are new.
    async fn count_new(&self, who: Actor) -> Result<i64>;
    async fn mark_read(&self, who: Actor, ids: &[Uuid], now: Time) -> Result<()>;
    /// All up to this one; what came later stays new.
    async fn mark_read_until(&self, who: Actor, last: Uuid, now: Time) -> Result<()>;
    /// What the mail of the day has yet to tell of the time before, by person.
    async fn for_the_day(&self, t: TenantId, before: Time) -> Result<Vec<(Uuid, Vec<Entry>)>>;
    /// It has told them.
    async fn told_the_day(&self, who: Actor, before: Time) -> Result<()>;
    /// Drops what is older.
    async fn forget(&self, t: TenantId, before: Time) -> Result<()>;
}

/// What waits for an answer in other modules.
#[async_trait]
pub trait Waits: Send + Sync {
    async fn waiting(&self, who: Actor) -> Result<Vec<Waiting>>;
}

/// So long the list goes back.
pub const KEPT: Duration = Duration::days(90);
/// So many entries come at once.
pub const PAGE: usize = 40;
/// When the mail of the day goes out, in UTC: a morning in Europe.
const HOUR: Duration = Duration::hours(6);

pub struct Service {
    pub store: Arc<dyn Store>,
    pub waits: Arc<dyn Waits>,
    pub hash: fn(&str) -> Vec<u8>,
    pub now: Clock,
    pub new_id: Ids,
}

impl Service {
    /// What somebody chose, or what goes for whoever chose nothing.
    pub async fn ways(&self, who: Actor) -> Result<Ways> {
        Ok(self.store.ways(who).await?.unwrap_or_default())
    }

    pub async fn choose_preset(&self, who: Actor, by: &Origin, preset: Preset) -> Result<Ways> {
        let mut ways = self.ways(who).await?;
        ways.choose_preset(preset);
        let words = preset.word().to_owned();
        self.save(who, by, &ways, words).await?;
        Ok(ways)
    }

    pub async fn choose(&self, who: Actor, by: &Origin, kind: Kind, way: Way) -> Result<Ways> {
        let mut ways = self.ways(who).await?;
        ways.choose(kind, way)?;
        let words = format!("{}: {}", kind.word(), way.words());
        self.save(who, by, &ways, words).await?;
        Ok(ways)
    }

    /// The log says it: somebody else at the account may have made it quieter.
    async fn save(&self, who: Actor, by: &Origin, ways: &Ways, words: String) -> Result<()> {
        let mut note = by.note((self.now)(), "notifications.choose", "account", who.id);
        note.after = Some(words);
        self.store.save_ways(who, ways, &note).await
    }

    /// Writes news into somebody's list, or down for the mail of the day.
    pub async fn keep(&self, who: Actor, news: &News, way: Way) -> Result<()> {
        // What waits is on top of the list by itself.
        let listed = way.listed && !news.kind.waits();
        let daily = way.mail == Mail::Daily;
        if !listed && !daily {
            return Ok(());
        }
        let entry = Entry {
            tenant: who.tenant,
            id: (self.new_id)(),
            account: who.id,
            kind: news.kind,
            event: news.event.as_deref().map(self.hash),
            title: news.title.clone(),
            text: news.text.clone(),
            target: news.target.clone(),
            at: (self.now)(),
            listed,
            read_at: None,
            daily,
        };
        self.store.keep(&entry).await
    }

    /// The entries before this one, the newest first, and whether there are more.
    pub async fn entries(
        &self,
        who: Actor,
        f: Filter,
        before: Option<Uuid>,
    ) -> Result<(Vec<Entry>, bool)> {
        let kinds: Vec<Kind> = Kind::ALL
            .into_iter()
            .filter(|k| f.administration.is_none_or(|a| a == k.for_admins()))
            .collect();
        let limit = i64::try_from(PAGE).unwrap_or(i64::MAX) + 1;
        let found = self.store.entries(who, &kinds, f.only_new, before, limit);
        let mut found = found.await?;
        let more = found.len() > PAGE;
        found.truncate(PAGE);
        Ok((found, more))
    }

    /// What waits for an answer, unless they do not want to see it here.
    pub async fn waiting(&self, who: Actor) -> Result<Vec<Waiting>> {
        let all = self.waits.waiting(who).await?;
        if all.is_empty() {
            return Ok(all);
        }
        let ways = self.ways(who).await?;
        let all = all.into_iter().filter(|w| ways.way(w.kind).listed);
        Ok(all.collect())
    }

    /// The number at the bell: what is new, and what waits.
    pub async fn count(&self, who: Actor) -> Result<i64> {
        let waiting = i64::try_from(self.waiting(who).await?.len())?;
        Ok(self.store.count_new(who).await? + waiting)
    }

    pub async fn mark_read(&self, who: Actor, ids: &[Uuid]) -> Result<()> {
        self.store.mark_read(who, ids, (self.now)()).await
    }

    pub async fn mark_read_until(&self, who: Actor, last: Uuid) -> Result<()> {
        self.store.mark_read_until(who, last, (self.now)()).await
    }

    /// Whom the mail of the day has something to tell. Whoever sends it calls
    /// `told` afterwards; until then the same comes again.
    pub async fn due(&self, t: TenantId) -> Result<Vec<Summary>> {
        let until = last_hour((self.now)());
        let mut all = vec![];
        for (account, entries) in self.store.for_the_day(t, until).await? {
            let who = Actor {
                tenant: t,
                id: account,
            };
            let ways = self.ways(who).await?;
            let waits = !self.waits.waiting(who).await?.is_empty();
            // Nobody has to hear of what they have read, or answered. But what
            // can never be silent comes anyway: somebody else may have read it.
            let worth = |e: &Entry| match e.kind.waits() {
                true => waits,
                false => e.read_at.is_none() || !e.kind.may_be_silent(),
            };
            let entries = entries.into_iter().filter(worth);
            all.push(Summary {
                account,
                until,
                entries: entries.map(|e| (ways.way(e.kind).address, e)).collect(),
            });
        }
        Ok(all)
    }

    pub async fn told(&self, t: TenantId, s: &Summary) -> Result<()> {
        let who = Actor {
            tenant: t,
            id: s.account,
        };
        self.store.told_the_day(who, s.until).await
    }

    /// Drops what is over.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.store.forget(t, (self.now)() - KEPT).await
    }
}

/// The last time that the hour of the daily mail struck.
fn last_hour(now: Time) -> Time {
    const DAY: i64 = 86_400;
    let hour = HOUR.whole_seconds();
    let days = (now.unix_timestamp() - hour).div_euclid(DAY);
    Time::UNIX_EPOCH + Duration::seconds(days * DAY + hour)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hour_strikes_once_a_day() {
        let at = |days, hours, seconds| {
            Time::UNIX_EPOCH
                + Duration::days(days)
                + Duration::hours(hours)
                + Duration::seconds(seconds)
        };
        for (now, struck) in [
            (at(3, 6, 0), at(3, 6, 0)),
            (at(3, 5, 3599), at(2, 6, 0)),
            (at(3, 23, 1), at(3, 6, 0)),
            (at(4, 0, 0), at(3, 6, 0)),
        ] {
            assert_eq!(last_hour(now), struck, "{now}");
        }
    }
}
