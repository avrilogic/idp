//! What is watched (docu/operations.md, "What is watched"): for the page of
//! administrators, for `/metrics`, and for a mail when a backup is late.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::{Arc, Mutex};

use idp_core::account::Late;
use idp_core::kernel::{Duration, Result, TenantId, Time};
use sqlx::Row;

use crate::backup::{Backups, What};
use crate::db::Db;
use crate::instance::{Instance, Overview, peer};
use crate::secrets::Argon;
use crate::sites::Sites;

pub mod rpc;

/// A night was left out.
const BACKUP: Duration = Duration::hours(36);
const JOURNAL: Duration = Duration::hours(1);
/// Per cent. Below, there is time to make room before anything stands still.
const FULL: u8 = 85;
/// So often it did not work that it is no chance any more.
const TRIES: i32 = 3;
/// An update of the other machine is no news.
const MISSING: Duration = Duration::minutes(10);
/// Somebody is told once in this time.
const AGAIN: Duration = Duration::DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Good,
    /// Somebody should look at it.
    Late,
    /// It is not set up.
    Off,
}

/// One thing that is watched; proto/idp/v1/health.proto says what the numbers
/// of each mean.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: &'static str,
    pub state: State,
    pub at: Option<Time>,
    pub count: i64,
}

fn late(yes: bool) -> State {
    if yes { State::Late } else { State::Good }
}

fn disk(full: Option<u8>) -> Item {
    Item {
        name: "disk",
        state: full.map_or(State::Off, |n| late(n >= FULL)),
        at: None,
        count: full.unwrap_or(0).into(),
    }
}

/// What is to be said about the two instances.
fn instances(o: &Overview, now: Time) -> Vec<Item> {
    let since = o.mine.alone_since;
    let since = since.and_then(|at| Time::from_unix_timestamp(at).ok());
    let span = |d| Duration::try_from(d).unwrap_or(Duration::MAX);
    let stranger = o.stranger.map(span).filter(|d| *d < AGAIN);
    let silent = o.witness.map(span);
    vec![
        Item {
            name: "copy",
            state: late(since.is_some_and(|at| now - at > MISSING)),
            at: since,
            count: i64::from(since.is_none()),
        },
        Item {
            name: "witness",
            state: silent.map_or(State::Off, |d| late(d > MISSING)),
            at: silent.filter(|d| *d > Duration::MINUTE).map(|d| now - d),
            count: 0,
        },
        Item {
            name: "stranger",
            state: late(stranger.is_some()),
            at: stranger.map(|d| now - d),
            count: i64::from(stranger.is_some()),
        },
    ]
}

/// One of two instances, as the one that answers sees it.
pub struct Half {
    pub number: u8,
    pub writes: bool,
    pub ready: bool,
    /// Empty if it does not answer.
    pub version: String,
    pub problem: String,
}

pub struct Health {
    pub db: Db,
    pub sites: Sites,
    pub backups: Option<Arc<Backups>>,
    pub secrets: Arc<Argon>,
    /// Whether a mail server is set.
    pub mail: bool,
    /// If there is a second instance.
    pub two: Option<Arc<Instance>>,
    /// When somebody was told of what.
    pub told: Mutex<BTreeMap<&'static str, Time>>,
}

impl Health {
    /// Both instances, or nothing if there is one.
    pub fn instances(&self) -> Vec<Half> {
        let Some(o) = self.two.as_ref().map(|two| two.overview()) else {
            return vec![];
        };
        let one = |s: &peer::State| Half {
            number: s.instance,
            writes: s.open,
            ready: s.streams && s.unfit.is_none(),
            version: s.version.clone(),
            problem: match (s.open, s.streams) {
                (true, _) => String::new(),
                (false, true) => s.unfit.clone().unwrap_or_default(),
                (false, false) => s.closed.clone(),
            },
        };
        let gone = Half {
            number: 3 - o.mine.instance,
            writes: false,
            ready: false,
            version: String::new(),
            problem: "it does not answer".to_owned(),
        };
        vec![one(&o.mine), o.other.as_ref().map_or(gone, one)]
    }

    /// What concerns all tenants.
    pub async fn shared(&self, now: Time) -> Result<Vec<Item>> {
        let mut all = vec![];
        match &self.backups {
            None => all.extend(["backup", "journal", "disk"].map(|name| Item {
                name,
                state: State::Off,
                at: None,
                count: 0,
            })),
            Some(backups) => {
                let last = backups.last(What::Backup)?;
                all.push(Item {
                    name: "backup",
                    state: late(last.is_none_or(|at| now - at > BACKUP)),
                    at: last,
                    count: backups.count(What::Backup)?.try_into()?,
                });
                let (at, count) = self.not_in_the_journal().await?;
                all.push(Item {
                    name: "journal",
                    state: late(at.is_some_and(|at| now - at > JOURNAL)),
                    at,
                    count,
                });
                all.push(disk(backups.full()));
            }
        }
        all.push(Item {
            name: "passwords",
            state: State::Good,
            at: None,
            count: self.secrets.waiting().try_into()?,
        });
        if let Some(two) = &self.two {
            all.extend(instances(&two.overview(), now));
        }
        Ok(all)
    }

    async fn not_in_the_journal(&self) -> Result<(Option<Time>, i64)> {
        let (mut oldest, mut count) = (None, 0);
        for t in self.sites.tenants.all().await? {
            let mut tx = self.db.tenant(t).await?;
            let (at, n): (Option<Time>, i64) = sqlx::query_as(
                "SELECT min(a.at), count(*) FROM audit a JOIN tenants t ON t.id = a.tenant_id \
                 WHERE a.tenant_id = $1 AND a.number > t.journaled",
            )
            .bind(t.0)
            .fetch_one(tx.on())
            .await?;
            oldest = oldest.into_iter().chain(at).min();
            count += n;
        }
        Ok((oldest, count))
    }

    /// What concerns one tenant.
    pub async fn of(&self, t: TenantId, now: Time) -> Result<Vec<Item>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query(
            "SELECT (SELECT count(*) FROM mails WHERE tenant_id = $1 AND done_at IS NULL \
                                                           AND (tries > 0 OR next_at <= $4)) AS mails, \
                    (SELECT coalesce(max(tries), 0) FROM mails WHERE tenant_id = $1) AS mail_tries, \
                    (SELECT count(*) FROM logouts WHERE tenant_id = $1) AS logouts, \
                    (SELECT coalesce(max(tries), 0) FROM logouts WHERE tenant_id = $1) AS logout_tries, \
                    (SELECT count(*) FROM streams WHERE tenant_id = $1 AND asked_at < $3) AS silent, \
                    (SELECT min(asked_at) FROM streams WHERE tenant_id = $1 AND asked_at < $3) AS silent_at, \
                    (SELECT count(*) FROM signing_keys WHERE tenant_id = $1) AS keys, \
                    (SELECT min(changes_at) FROM signing_keys WHERE tenant_id = $1) AS key_at, \
                    (SELECT count(*) FROM (SELECT at, action FROM audit WHERE tenant_id = $1 \
                                           ORDER BY number DESC LIMIT 1000) l \
                     WHERE l.action = 'session.refuse' AND l.at > $2) AS refused",
        )
        .bind(t.0)
        .bind(now - Duration::HOUR)
        .bind(now - MISSING)
        .bind(now)
        .fetch_one(tx.on())
        .await?;
        let waiting = |name, count, tries| -> Result<Item> {
            Ok(Item {
                name,
                state: late(row.try_get::<i32, _>(tries)? >= TRIES),
                at: None,
                count: row.try_get(count)?,
            })
        };
        let mut mail = waiting("mail", "mails", "mail_tries")?;
        if !self.mail {
            mail.state = State::Off;
        }
        let key_at: Option<Time> = row.try_get("key_at")?;
        Ok(vec![
            mail,
            waiting("logouts", "logouts", "logout_tries")?,
            Item {
                name: "events",
                state: late(row.try_get::<i64, _>("silent")? > 0),
                at: row.try_get("silent_at")?,
                count: row.try_get("silent")?,
            },
            Item {
                name: "keys",
                state: late(key_at.is_some_and(|at| now - at > Duration::DAY)),
                at: key_at,
                count: row.try_get("keys")?,
            },
            Item {
                name: "refused",
                state: State::Good,
                at: None,
                count: row.try_get("refused")?,
            },
        ])
    }

    /// Everything as numbers, in the format of Prometheus.
    pub async fn metrics(&self, now: Time) -> Result<String> {
        let mut text = format!("idp_info{{version=\"{}\"}} 1\n", crate::VERSION);
        let mut write = |i: &Item, label: &str| -> Result<()> {
            let name = i.name;
            writeln!(text, "idp_{name}{label} {}", i.count)?;
            let late = u8::from(i.state == State::Late);
            writeln!(text, "idp_{name}_late{label} {late}")?;
            if let Some(at) = i.at {
                let at = at.unix_timestamp();
                writeln!(text, "idp_{name}_timestamp_seconds{label} {at}")?;
            }
            Ok(())
        };
        for item in self.shared(now).await? {
            write(&item, "")?;
        }
        for t in self.sites.tenants.all().await? {
            // A host has no letters that would have to be written differently.
            let host = self.sites.tenants.by_id(t).await?.host;
            for item in self.of(t, now).await? {
                write(&item, &format!("{{tenant=\"{host}\"}}"))?;
            }
        }
        Ok(text)
    }

    /// What administrators have to hear of now by mail, and since when it is so.
    pub async fn to_tell(&self, now: Time) -> Result<Vec<(Late, Option<Time>)>> {
        let items = self.shared(now).await?;
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        let mut news = vec![];
        for item in items {
            let what = match item.name {
                "backup" => Late::Backup,
                "journal" => Late::Journal,
                "disk" => Late::Disk,
                "copy" => Late::Copy,
                "witness" => Late::Witness,
                "stranger" => Late::Stranger,
                _ => continue,
            };
            if item.state != State::Late {
                told.remove(item.name);
            } else if told.get(item.name).is_none_or(|at| now - *at >= AGAIN) {
                told.insert(item.name, now);
                news.push((what, item.at));
            }
        }
        Ok(news)
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::Origin;

    use super::*;
    use crate::config::Config;
    use crate::db::testdb;
    use crate::seal::Keys;
    use crate::{Parts, audit, now};

    #[tokio::test]
    async fn a_late_backup_is_told_once_a_day() {
        testdb::with(async |db| {
            let dir =
                std::env::temp_dir().join(format!("idp-{}", idp_core::kernel::Uuid::now_v7()));
            let key = crate::backup::new_key().1;
            let cfg = Config::load(|name| match name {
                "IDP_DATABASE_URL" => Some("x".into()),
                "IDP_BACKUP_DIR" => Some(dir.to_string_lossy().into_owned()),
                "IDP_BACKUP_KEY" => Some(key.clone()),
                _ => None,
            });
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            db.check_key(&keys).await.unwrap();
            let parts = Parts::new(&cfg.unwrap(), db.clone(), keys).await.unwrap();
            let me = Origin::command();
            let t = parts.sites.tenants.create(&me, "id.test", None, "T");
            let t = t.await.unwrap().id;
            let (h, start) = (&parts.health, now());
            let told = async |after: Duration| -> Vec<Late> {
                let all = h.to_tell(start + after).await.unwrap();
                let all = all.into_iter().map(|(what, _)| what);
                // How full the disk of this machine is says nothing here.
                all.filter(|what| *what != Late::Disk).collect()
            };
            assert_eq!(told(Duration::ZERO).await, [Late::Backup], "there is none");
            assert_eq!(told(Duration::MINUTE).await, []);

            audit::pg::seal(&db, t, start).await.unwrap();
            let backups = parts.backups.as_ref().unwrap();
            backups.every_minute(start).await.unwrap();
            assert_eq!(told(Duration::MINUTE).await, [], "all is well");
            let good = h.shared(start).await.unwrap();
            assert_eq!((good[0].state, good[0].count), (State::Good, 1));
            assert_eq!((good[1].state, good[1].count), (State::Good, 0));

            // Something is written, and nobody takes it away any more.
            parts
                .sites
                .tenants
                .change(t, &me, "U", false, true, 3)
                .await
                .unwrap();
            assert_eq!(told(Duration::hours(2)).await, [Late::Journal]);
            assert_eq!(
                told(Duration::hours(37)).await,
                [Late::Backup, Late::Journal]
            );
            assert_eq!(told(Duration::hours(60)).await, []);

            let text = h.metrics(start + Duration::hours(37)).await.unwrap();
            for line in [
                "idp_backup 1",
                "idp_backup_late 1",
                "idp_journal 1",
                "idp_mail{tenant=\"id.test\"} 0",
                "idp_passwords 0",
            ] {
                assert!(text.lines().any(|l| l == line), "{line} in\n{text}");
            }
            std::fs::remove_dir_all(dir).unwrap();
        })
        .await;
    }
}
