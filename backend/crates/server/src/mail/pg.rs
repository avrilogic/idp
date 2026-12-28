//! Stores the mails that wait. They are sealed: some carry a code or a link
//! that opens an account. And says whose turn it is to send them.

use std::sync::Arc;

use idp_core::kernel::{Result, TenantId, Time, Uuid, async_trait};
use idp_core::mail::{self, Letter, Mail, Next, TURN, Waiting};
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

#[async_trait]
impl mail::Store for Store {
    async fn add(&self, mails: &[Waiting], now: Time) -> Result<()> {
        let Some(first) = mails.first() else {
            return Ok(());
        };
        let mut tx = self.db.tenant(first.tenant).await?;
        for m in mails {
            let l = &m.mail.letter;
            // In this order since 0005; an older idp reads the first three.
            let letter = json!([m.mail.to, l.subject, l.text, l.html]).to_string();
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
        let letter: Value = serde_json::from_slice(&self.keys.open(place((t, id)), &letter)?)?;
        let part = |n: usize| letter[n].as_str().unwrap_or_default().to_owned();
        Ok(Next::Send(Box::new(Waiting {
            tenant: t,
            id,
            mail: Mail {
                to: part(0),
                letter: Letter {
                    subject: part(1),
                    text: part(2),
                    html: part(3),
                },
            },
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

    use idp_core::kernel::{Duration, Kind, refusal};
    use idp_core::mail::{Mailer, Service, Store as _};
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
