//! Stores the mails that wait. They are sealed: some carry a code or a link
//! that opens an account.

use std::sync::Arc;

use idp_core::kernel::{Result, TenantId, Time, async_trait};
use idp_core::mail::{self, Mail, Waiting};
use serde_json::{Value, json};
use sqlx::Row;

use crate::db::Db;
use crate::seal::{Keys, Place};

/// So many are sent in one go.
const AT_ONCE: i64 = 50;

pub struct Store {
    pub db: Db,
    pub keys: Arc<Keys>,
}

fn place(m: (TenantId, idp_core::kernel::Uuid)) -> Place {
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
            let letter = json!([m.mail.to, m.mail.subject, m.mail.text]).to_string();
            sqlx::query(
                "INSERT INTO mails (tenant_id, id, letter, next_at, expires_at) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(m.tenant.0)
            .bind(m.id)
            .bind(self.keys.seal(place((m.tenant, m.id)), letter.as_bytes())?)
            .bind(now)
            .bind(m.expires_at)
            .execute(tx.on())
            .await?;
        }
        tx.commit().await
    }

    async fn take(&self, t: TenantId, now: Time, again: Time) -> Result<Vec<Waiting>> {
        let mut tx = self.db.tenant(t).await?;
        let rows = sqlx::query(
            "UPDATE mails SET next_at = $3 WHERE tenant_id = $1 AND id IN \
                 (SELECT id FROM mails WHERE tenant_id = $1 AND next_at <= $2 \
                  ORDER BY next_at LIMIT $4 FOR UPDATE SKIP LOCKED) \
             RETURNING id, letter, tries, expires_at",
        )
        .bind(t.0)
        .bind(now)
        .bind(again)
        .bind(AT_ONCE)
        .fetch_all(tx.on())
        .await?;
        tx.commit().await?;
        let read = |row: &sqlx::postgres::PgRow| {
            let id = row.try_get("id")?;
            let letter: Vec<u8> = row.try_get("letter")?;
            let letter: Value = serde_json::from_slice(&self.keys.open(place((t, id)), &letter)?)?;
            let part = |n: usize| letter[n].as_str().unwrap_or_default().to_owned();
            Ok(Waiting {
                tenant: t,
                id,
                mail: Mail {
                    to: part(0),
                    subject: part(1),
                    text: part(2),
                },
                tries: row.try_get("tries")?,
                expires_at: row.try_get("expires_at")?,
            })
        };
        rows.iter().map(read).collect()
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

    async fn remove(&self, m: &Waiting) -> Result<()> {
        let mut tx = self.db.tenant(m.tenant).await?;
        sqlx::query("DELETE FROM mails WHERE tenant_id = $1 AND id = $2")
            .bind(m.tenant.0)
            .bind(m.id)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    use idp_core::kernel::{Duration, Kind, Uuid, refusal};
    use idp_core::mail::{Mailer, Service, Store as _};

    use super::*;
    use crate::db::testdb;

    static MINUTES: AtomicI64 = AtomicI64::new(0);

    fn now() -> Time {
        Time::UNIX_EPOCH + Duration::minutes(MINUTES.load(Ordering::SeqCst))
    }

    /// A mail server that may be away.
    #[derive(Default)]
    struct Server {
        away: Mutex<bool>,
        took: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Mailer for Server {
        async fn ready(&self) -> Result<()> {
            match *self.away.lock().unwrap() {
                true => Err(refusal(Kind::Precondition, "away")),
                false => Ok(()),
            }
        }
        async fn send(&self, m: &Mail) -> Result<()> {
            self.ready().await?;
            self.took.lock().unwrap().push(m.to.clone());
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_mail_waits_for_the_server() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let server = Arc::new(Server::default());
            let s = Service {
                store: Arc::new(Store {
                    db: db.clone(),
                    keys: keys.clone(),
                }),
                mailer: Some(server.clone()),
                now,
                new_id: Uuid::now_v7,
            };
            let post = async |to: &str, length| {
                let text = ("Subject", "Text");
                s.post(t, vec![to.to_owned()], text, length).await.unwrap();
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
            assert_eq!(*server.took.lock().unwrap(), ["long@example.test"]);

            // Another tenant sees none of it.
            let other = testdb::tenant(&db, "b").await;
            post("late@example.test", Duration::DAY).await;
            let store = Store { db, keys };
            assert_eq!(store.take(other, now(), now()).await.unwrap(), []);
            let mut mail = store.take(t, now(), now()).await.unwrap().remove(0);
            mail.tenant = other;
            store.put_off(&mail, now() + Duration::DAY).await.unwrap();
            store.remove(&mail).await.unwrap();
            assert_eq!(store.take(t, now(), now()).await.unwrap().len(), 1);
        })
        .await;
    }
}
