//! Stores the mails that wait. They are sealed: some carry a code or a link
//! that opens an account. And says whose turn it is to send them.

use std::sync::Arc;

use idp_core::kernel::{Result, TenantId, Time, Uuid, async_trait};
use idp_core::mail::{self, Growing, Letter, Mail, Next, TURN, Thing, Waiting};
use serde_json::{Value, json};
use sqlx::Row;

use crate::db::Db;
use crate::seal::{Keys, Place};

pub struct Store {
    pub db: Db,
    pub keys: Arc<Keys>,
}

fn place(m: (TenantId, Uuid)) -> Place {
    Place {
        tenant: m.0,
        what: "mails.letter",
        row: m.1,
    }
}

/// The first three since 0005, the fourth since 0024, and since 0028 what a mail
/// that grows is made of. An older idp reads what it knows.
fn write(m: &Mail, things: &[Thing]) -> String {
    let l = &m.letter;
    let thing = |t: &Thing| json!([t.title, t.text, t.at.unix_timestamp()]);
    let things: Vec<Value> = things.iter().map(thing).collect();
    json!([m.to, l.subject, l.text, l.html, things]).to_string()
}

fn read(letter: &[u8]) -> Result<(Mail, Vec<Thing>)> {
    let letter: Value = serde_json::from_slice(letter)?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let thing = |t: &Value| -> Result<Thing> {
        Ok(Thing {
            title: text(&t[0]),
            text: text(&t[1]),
            at: Time::from_unix_timestamp(t[2].as_i64().unwrap_or_default())?,
        })
    };
    let things = letter[4].as_array().into_iter().flatten().map(thing);
    let mail = Mail {
        to: text(&letter[0]),
        letter: Letter {
            subject: text(&letter[1]),
            text: text(&letter[2]),
            html: text(&letter[3]),
        },
    };
    Ok((mail, things.collect::<Result<_>>()?))
}

#[async_trait]
impl mail::Store for Store {
    async fn add(&self, mails: &[Waiting], now: Time) -> Result<()> {
        let Some(first) = mails.first() else {
            return Ok(());
        };
        let mut tx = self.db.tenant(first.tenant).await?;
        for m in mails {
            let letter = write(&m.mail, &[]);
            sqlx::query(
                "INSERT INTO mails (tenant_id, id, letter, next_at, expires_at, event) \
                 VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (tenant_id, event) DO NOTHING",
            )
            .bind(m.tenant.0)
            .bind(m.id)
            .bind(self.keys.seal(place((m.tenant, m.id)), letter.as_bytes())?)
            .bind(now)
            .bind(m.expires_at)
            .bind(&m.event)
            .execute(tx.on())
            .await?;
        }
        tx.commit().await
    }

    async fn grow(
        &self,
        t: TenantId,
        name: &[u8],
        grow: &(dyn Fn(Option<Growing>) -> Growing + Send + Sync),
    ) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('mail ' || $1 || encode($2, 'hex'), 0))",
        )
        .bind(t.0.to_string())
        .bind(name)
        .execute(tx.on())
        .await?;
        // Whoever begins to send it moves next_at, before this or after it: then
        // it goes out with what is written here.
        let row = sqlx::query(
            "SELECT id, letter, expires_at, grows_until FROM mails \
             WHERE tenant_id = $1 AND name = $2 AND next_at = grows_until AND done_at IS NULL FOR UPDATE",
        )
        .bind(t.0)
        .bind(name)
        .fetch_optional(tx.on())
        .await?;
        let before = match row {
            None => None,
            Some(row) => {
                let id = row.try_get("id")?;
                let letter: Vec<u8> = row.try_get("letter")?;
                let (mail, things) = read(&self.keys.open(place((t, id)), &letter)?)?;
                Some(Growing {
                    mail: Waiting {
                        tenant: t,
                        id,
                        mail,
                        tries: 0,
                        expires_at: row.try_get("expires_at")?,
                        event: None,
                    },
                    things,
                    until: row.try_get("grows_until")?,
                })
            }
        };
        let Growing {
            mail,
            things,
            until,
        } = grow(before);
        let letter = write(&mail.mail, &things);
        sqlx::query(
            "INSERT INTO mails (tenant_id, id, letter, next_at, grows_until, expires_at, name) \
             VALUES ($1, $2, $3, $4, $4, $5, $6) \
             ON CONFLICT (tenant_id, id) DO UPDATE SET letter = excluded.letter, next_at = excluded.next_at, \
                 grows_until = excluded.grows_until, expires_at = excluded.expires_at",
        )
        .bind(t.0)
        .bind(mail.id)
        .bind(self.keys.seal(place((t, mail.id)), letter.as_bytes())?)
        .bind(until)
        .bind(mail.expires_at)
        .bind(name)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn next(&self, t: TenantId, sender: Uuid, now: Time) -> Result<Next> {
        let mut tx = self.db.tenant(t).await?;
        // Whoever comes second waits here until the first one has looked for
        // what is due, so nothing falls between the two.
        let mine = sqlx::query(
            "INSERT INTO mail_turns AS m (tenant_id, sender, until) \
             VALUES ($1, $2, clock_timestamp() + make_interval(secs => $3)) \
             ON CONFLICT (tenant_id) DO UPDATE SET sender = excluded.sender, until = excluded.until \
             WHERE m.sender = excluded.sender OR m.until < clock_timestamp()",
        )
        .bind(t.0)
        .bind(sender)
        .bind(TURN.as_seconds_f64())
        .execute(tx.on())
        .await?
        .rows_affected();
        if mine == 0 {
            return Ok(Next::NotMyTurn);
        }
        // What runs out first: a code before news.
        let row = sqlx::query(
            "UPDATE mails SET next_at = $3 WHERE tenant_id = $1 AND id = \
                 (SELECT id FROM mails WHERE tenant_id = $1 AND next_at <= $2 AND done_at IS NULL \
                  ORDER BY expires_at, id LIMIT 1) \
             RETURNING id, letter, tries, expires_at, event",
        )
        .bind(t.0)
        .bind(now)
        .bind(now + TURN)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else {
            sqlx::query("DELETE FROM mail_turns WHERE tenant_id = $1")
                .bind(t.0)
                .execute(tx.on())
                .await?;
            tx.commit().await?;
            return Ok(Next::Nothing);
        };
        tx.commit().await?;
        let id = row.try_get("id")?;
        let letter: Vec<u8> = row.try_get("letter")?;
        let (mail, _) = read(&self.keys.open(place((t, id)), &letter)?)?;
        Ok(Next::Send(Box::new(Waiting {
            tenant: t,
            id,
            mail,
            tries: row.try_get("tries")?,
            expires_at: row.try_get("expires_at")?,
            event: row.try_get("event")?,
        })))
    }

    async fn put_off(&self, m: &Waiting, until: Time) -> Result<()> {
        let mut tx = self.db.tenant(m.tenant).await?;
        sqlx::query(
            "UPDATE mails SET next_at = $3, tries = tries + 1 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(m.tenant.0)
        .bind(m.id)
        .bind(until)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn done(&self, m: &Waiting, now: Time) -> Result<()> {
        let mut tx = self.db.tenant(m.tenant).await?;
        let sql = match &m.event {
            Some(_) => {
                "UPDATE mails SET letter = NULL, tries = 0, next_at = 'infinity', done_at = $3 \
                 WHERE tenant_id = $1 AND id = $2"
            }
            None => {
                "DELETE FROM mails WHERE tenant_id = $1 AND id = $2 AND $3::timestamptz IS NOT NULL"
            }
        };
        sqlx::query(sql)
            .bind(m.tenant.0)
            .bind(m.id)
            .bind(now)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }

    async fn forget(&self, t: TenantId, before: Time) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        sqlx::query("DELETE FROM mails WHERE tenant_id = $1 AND done_at < $2")
            .bind(t.0)
            .bind(before)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    use idp_core::kernel::{Actor, Duration, Kind, refusal};
    use idp_core::mail::{LONGEST_GROWTH, Mailer, Service, Store as _};
    use tokio::sync::Notify;

    use super::*;
    use crate::db::testdb;
    use crate::secrets::digest;

    /// A mail server that may be away, or not answer.
    #[derive(Default)]
    struct Server {
        away: Mutex<bool>,
        silent: Mutex<bool>,
        asked: Notify,
        took: Mutex<Vec<(Uuid, String)>>,
        subjects: Mutex<Vec<String>>,
    }

    impl Server {
        fn took(&self) -> Vec<String> {
            let took = self.took.lock().unwrap();
            took.iter().map(|(_, to)| to.clone()).collect()
        }
    }

    #[async_trait]
    impl Mailer for Server {
        async fn ready(&self) -> Result<()> {
            match *self.away.lock().unwrap() {
                true => Err(refusal(Kind::Precondition, "away")),
                false => Ok(()),
            }
        }
        async fn send(&self, id: Uuid, m: &Mail) -> Result<()> {
            self.ready().await?;
            self.took.lock().unwrap().push((id, m.to.clone()));
            let subject = m.letter.subject.clone();
            self.subjects.lock().unwrap().push(subject);
            let silent = *self.silent.lock().unwrap();
            if silent {
                self.asked.notify_one();
                std::future::pending::<()>().await;
            }
            Ok(())
        }
    }

    fn process(db: &Db, keys: &Arc<Keys>, server: &Arc<Server>, now: fn() -> Time) -> Arc<Service> {
        Arc::new(Service {
            store: Arc::new(Store {
                db: db.clone(),
                keys: keys.clone(),
            }),
            mailer: Some(server.clone()),
            hash: digest,
            now,
            new_id: Uuid::now_v7,
        })
    }

    fn letter() -> Letter {
        Letter {
            subject: "Subject".into(),
            text: "Text".into(),
            html: "<p>Text</p>".into(),
        }
    }

    #[tokio::test]
    async fn a_mail_waits_for_the_server() {
        static MINUTES: AtomicI64 = AtomicI64::new(0);
        fn now() -> Time {
            Time::UNIX_EPOCH + Duration::minutes(MINUTES.load(Ordering::SeqCst))
        }
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let server = Arc::new(Server::default());
            let s = process(&db, &keys, &server, now);
            let post = async |to: &str, length| {
                let to = vec![to.to_owned()];
                s.post(t, to, &letter(), length, None).await.unwrap();
            };
            *server.away.lock().unwrap() = true;
            post("long@example.test", Duration::DAY).await;
            post("short@example.test", Duration::minutes(10)).await;
            assert_eq!(s.deliver(t).await.unwrap().len(), 2);
            assert_eq!(s.deliver(t).await.unwrap().len(), 0, "not at once again");
            MINUTES.store(1, Ordering::SeqCst);
            assert_eq!(s.deliver(t).await.unwrap().len(), 2);
            *server.away.lock().unwrap() = false;
            MINUTES.store(11, Ordering::SeqCst);
            // What has run out does not go out any more; the other does, once.
            assert_eq!(s.deliver(t).await.unwrap().len(), 1);
            assert_eq!(s.deliver(t).await.unwrap().len(), 0);
            assert_eq!(server.took(), ["long@example.test"]);

            // What runs out first goes first.
            post("news@example.test", Duration::DAY).await;
            post("code@example.test", Duration::minutes(10)).await;
            s.deliver(t).await.unwrap();
            assert_eq!(
                server.took()[1..],
                ["code@example.test", "news@example.test"]
            );

            // Another tenant sees none of it.
            let other = testdb::tenant(&db, "b").await;
            let me = Uuid::now_v7();
            s.post(
                t,
                vec!["late@example.test".into()],
                &letter(),
                Duration::DAY,
                Some("e"),
            )
            .await
            .unwrap();
            let store = Store { db, keys };
            assert_eq!(store.next(other, me, now()).await.unwrap(), Next::Nothing);
            let Next::Send(mut mail) = store.next(t, me, now()).await.unwrap() else {
                panic!("it is due");
            };
            assert_eq!(mail.mail.letter, letter());
            mail.tenant = other;
            store.put_off(&mail, now() + Duration::DAY).await.unwrap();
            store.done(&mail, now()).await.unwrap();
            store.forget(other, now() + Duration::DAY).await.unwrap();
            MINUTES.store(13, Ordering::SeqCst);
            assert!(matches!(
                store.next(t, me, now()).await.unwrap(),
                Next::Send(_)
            ));
        })
        .await;
    }

    /// Six changes in two minutes are one mail, and nobody can hold it up (T15).
    #[tokio::test]
    async fn several_changes_go_out_in_one_mail() {
        static MINUTES: AtomicI64 = AtomicI64::new(0);
        fn now() -> Time {
            Time::UNIX_EPOCH + Duration::minutes(MINUTES.load(Ordering::SeqCst))
        }
        const QUIET: Duration = Duration::minutes(3);
        async fn gather(s: &Service, tenant: TenantId, to: &[&str], what: &str) {
            let who = Actor {
                tenant,
                id: Uuid::nil(),
            };
            let to = to.iter().map(|&to| to.to_owned()).collect();
            let thing = Thing {
                title: what.to_owned(),
                text: String::new(),
                at: now(),
            };
            let write = |all: &[Thing]| {
                let all: Vec<&str> = all.iter().map(|t| t.title.as_str()).collect();
                Letter {
                    subject: all.join(" "),
                    ..letter()
                }
            };
            let wait = (QUIET, Duration::DAY);
            s.gather(who, to, &thing, wait, &write).await.unwrap();
        }
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let other = testdb::tenant(&db, "b").await;
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let server = Arc::new(Server::default());
            let [one, two] = [(); 2].map(|()| process(&db, &keys, &server, now));
            let told = async |s: &Service, minute: i64| -> Vec<String> {
                MINUTES.store(minute, Ordering::SeqCst);
                s.deliver(t).await.unwrap();
                std::mem::take(&mut *server.subjects.lock().unwrap())
            };
            let (ada, bob) = ("ada@example.test", "ada@mail.example.test");

            // Each begins the time anew, at whichever process it arrives.
            gather(&one, t, &[ada, bob], "a").await;
            assert_eq!(told(&one, 2).await, [""; 0]);
            gather(&two, t, &[ada], "b").await;
            assert_eq!(told(&one, 4).await, ["a"], "nothing more for this address");
            gather(&one, t, &[ada], "c").await;
            assert_eq!(told(&two, 6).await, [""; 0]);
            // Another tenant has nothing to do with it.
            gather(&one, other, &[ada], "x").await;
            assert_eq!(told(&two, 7).await, ["a b c"]);
            assert_eq!(told(&one, 60).await, [""; 0], "once");

            // Whoever goes on and on does not hold it up.
            let mut before = vec![];
            for minute in 100..130 {
                before.extend(told(&one, minute).await);
                gather(&one, t, &[ada], &minute.to_string()).await;
            }
            let first = format!(
                "100 {}",
                (101..115)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            assert_eq!(before[0], first, "after {LONGEST_GROWTH}");
            assert_eq!(told(&one, 133).await.len(), 1);

            // What comes while one is on its way has a mail of its own.
            *server.away.lock().unwrap() = true;
            gather(&one, t, &[ada], "d").await;
            MINUTES.store(136, Ordering::SeqCst);
            assert_eq!(one.deliver(t).await.unwrap().len(), 1);
            gather(&one, t, &[ada], "e").await;
            *server.away.lock().unwrap() = false;
            assert_eq!(told(&one, 137).await, ["d"]);
            assert_eq!(told(&one, 139).await, ["e"]);

            // All at the same moment, and none is lost.
            let all = (0..12).map(|n| {
                let s = [&one, &two][n % 2].clone();
                tokio::spawn(async move { gather(&s, t, &["ada@example.test"], "f").await })
            });
            for one in all.collect::<Vec<_>>() {
                one.await.unwrap();
            }
            assert_eq!(told(&two, 150).await, [["f"; 12].join(" ")]);
        })
        .await;
    }

    #[tokio::test]
    async fn two_processes_tell_an_event_once() {
        fn now() -> Time {
            Time::UNIX_EPOCH
        }
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let server = Arc::new(Server::default());
            let both = [(); 2].map(|()| process(&db, &keys, &server, now));
            for round in 0..10 {
                let event = format!("event {round}");
                let notice = both.iter().map(|s| {
                    let (s, event) = (s.clone(), event.clone());
                    tokio::spawn(async move {
                        let to = vec!["ada@example.test".into(), "bob@example.test".into()];
                        let letter = letter();
                        let post = s.post(t, to, &letter, Duration::DAY, Some(&event));
                        post.await.unwrap();
                        s.deliver(t).await.unwrap();
                    })
                });
                for one in notice.collect::<Vec<_>>() {
                    one.await.unwrap();
                }
                assert_eq!(
                    server.took().len(),
                    2 * (round + 1),
                    "one for each of the two"
                );
            }
            // The letters are gone, and later the events as well.
            let store = &both[0].store;
            let left = "SELECT count(*) FROM mails WHERE letter IS NULL AND done_at IS NOT NULL";
            let count = async || -> i64 {
                let mut tx = db.tenant(t).await.unwrap();
                sqlx::query_scalar(left).fetch_one(tx.on()).await.unwrap()
            };
            assert_eq!(count().await, 20);
            store.forget(t, now() + Duration::SECOND).await.unwrap();
            assert_eq!(count().await, 0);
        })
        .await;
    }

    #[tokio::test]
    async fn another_one_goes_on_when_the_sender_is_gone() {
        static MINUTES: AtomicI64 = AtomicI64::new(0);
        fn now() -> Time {
            Time::UNIX_EPOCH + Duration::minutes(MINUTES.load(Ordering::SeqCst))
        }
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let server = Arc::new(Server::default());
            let [one, two] = [(); 2].map(|()| process(&db, &keys, &server, now));
            let post = async |s: &Service, to: &str, length| {
                let to = vec![to.to_owned()];
                s.post(t, to, &letter(), length, None).await.unwrap();
            };
            // The first one is in the middle of it, and then it is gone.
            post(&one, "first@example.test", Duration::HOUR).await;
            *server.silent.lock().unwrap() = true;
            let sending = tokio::spawn({
                let one = one.clone();
                async move { one.deliver(t).await }
            });
            server.asked.notified().await;
            *server.silent.lock().unwrap() = false;
            post(&two, "second@example.test", Duration::DAY).await;
            two.deliver(t).await.unwrap();
            assert_eq!(server.took(), ["first@example.test"], "it is not its turn");
            sending.abort();

            // A minute later, by both clocks.
            MINUTES.store(1, Ordering::SeqCst);
            let mut tx = db.tenant(t).await.unwrap();
            let over = "UPDATE mail_turns SET until = until - interval '61 s'";
            sqlx::query(over).execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
            two.deliver(t).await.unwrap();
            let took = server.took();
            assert_eq!(took[1..], ["first@example.test", "second@example.test"]);
            // The server had taken it, but nobody could write that down: it
            // comes twice, and is known by its id.
            let ids = server.took.lock().unwrap();
            assert_eq!(ids[0].0, ids[1].0);
        })
        .await;
    }
}
