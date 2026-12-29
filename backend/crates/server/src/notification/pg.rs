//! Stores what people are told, and which ways they chose.

use std::collections::BTreeMap;

use idp_core::kernel::{Actor, Note, Result, TenantId, Time, Uuid, async_trait};
use idp_core::notification::{self, Entry, Kind, Mail, Preset, Program, Way, Ways};
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, Row};

use crate::db::Db;

pub struct Store(pub Db);

const COLUMNS: &str =
    "id, account_id, kind, event, title, text, target, at, listed, read_at, daily";

/// None: a newer idp wrote it, of a kind that this one does not know.
fn read(t: TenantId, row: &PgRow) -> Result<Option<Entry>> {
    let Some(kind) = Kind::read(row.try_get("kind")?) else {
        return Ok(None);
    };
    Ok(Some(Entry {
        tenant: t,
        id: row.try_get("id")?,
        account: row.try_get("account_id")?,
        kind,
        event: row.try_get("event")?,
        title: row.try_get("title")?,
        text: row.try_get("text")?,
        target: row.try_get("target")?,
        at: row.try_get("at")?,
        listed: row.try_get("listed")?,
        read_at: row.try_get("read_at")?,
        daily: row.try_get("daily")?,
    }))
}

fn write_ways(ways: &Ways) -> Value {
    let own = ways.own().iter().map(|(kind, w)| {
        let way = json!({"listed": w.listed, "mail": w.mail.word(), "address": w.address});
        (kind.word().to_owned(), way)
    });
    Value::Object(own.collect::<Map<_, _>>())
}

/// What this idp does not know counts as not chosen.
fn read_ways(preset: &str, own: &Value) -> Ways {
    let all = own.as_object().into_iter().flatten();
    let way = |(kind, w): (&String, &Value)| {
        let address = w["address"].as_str().and_then(|a| Uuid::parse_str(a).ok());
        let way = Way {
            listed: w["listed"].as_bool()?,
            mail: Mail::read(w["mail"].as_str()?)?,
            address,
        };
        Some((Kind::read(kind)?, way))
    };
    Ways::restore(
        Preset::read(preset).unwrap_or_default(),
        all.filter_map(way),
    )
}

#[async_trait]
impl notification::Programs for Store {
    async fn used_by(&self, who: Actor) -> Result<Vec<Program>> {
        let mut tx = self.0.tenant(who.tenant).await?;
        let rows = sqlx::query(
            "SELECT c.id, c.name, c.icon, coalesce(h.notifications, false) AS can_be_asked, p.address_id, \
                    follows_addresses(k.tenant_id, k.client_id, k.account_id) AS takes_address, \
                    (SELECT substring(r.at FROM '^https?://[^/?#]+') \
                     FROM unnest(c.redirects) WITH ORDINALITY AS r (at, n) \
                     WHERE r.at ~ '^https?://' ORDER BY r.n LIMIT 1) AS home \
             FROM client_accounts k \
             JOIN clients c ON c.tenant_id = k.tenant_id AND c.id = k.client_id \
             LEFT JOIN channels h ON h.tenant_id = k.tenant_id AND h.client_id = k.client_id \
             LEFT JOIN program_addresses p ON p.tenant_id = k.tenant_id AND p.client_id = k.client_id \
                                              AND p.account_id = k.account_id \
             WHERE k.tenant_id = $1 AND k.account_id = $2 AND may_use(k.tenant_id, k.client_id, k.account_id) \
             ORDER BY lower(c.name), c.id",
        )
        .bind(who.tenant.0)
        .bind(who.id)
        .fetch_all(tx.on())
        .await?;
        let read = |row: &PgRow| {
            Ok(Program {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                icon: row.try_get("icon")?,
                home: row.try_get("home")?,
                can_be_asked: row.try_get("can_be_asked")?,
                takes_address: row.try_get("takes_address")?,
                address: row.try_get("address_id")?,
            })
        };
        rows.iter().map(read).collect()
    }

    async fn language(&self, who: Actor) -> Result<Option<String>> {
        let mut tx = self.0.tenant(who.tenant).await?;
        let found = "SELECT language FROM accounts WHERE tenant_id = $1 AND id = $2";
        let found = sqlx::query_scalar(found)
            .bind(who.tenant.0)
            .bind(who.id)
            .fetch_optional(tx.on())
            .await?;
        Ok(found.flatten())
    }

    async fn heard(&self, t: TenantId, program: &str, can: bool, now: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query(
            "INSERT INTO channels (tenant_id, client_id, notifications, heard_at) \
             SELECT tenant_id, id, $3, $4 FROM clients WHERE tenant_id = $1 AND id = $2 \
             ON CONFLICT (tenant_id, client_id) DO UPDATE SET notifications = $3, heard_at = $4",
        )
        .bind(t.0)
        .bind(program)
        .bind(can)
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn log(&self, t: TenantId, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        tx.note(note).await?;
        tx.commit().await
    }
}

#[async_trait]
impl notification::Store for Store {
    async fn ways(&self, who: Actor) -> Result<Option<Ways>> {
        let mut tx = self.0.tenant(who.tenant).await?;
        let row = sqlx::query(
            "SELECT preset, own FROM notification_ways WHERE tenant_id = $1 AND account_id = $2",
        )
        .bind(who.tenant.0)
        .bind(who.id)
        .fetch_optional(tx.on())
        .await?;
        let read = |row: PgRow| Ok(read_ways(row.try_get("preset")?, &row.try_get("own")?));
        row.map(read).transpose()
    }

    async fn save_ways(&self, who: Actor, ways: &Ways, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(who.tenant).await?;
        sqlx::query(
            "INSERT INTO notification_ways (tenant_id, account_id, preset, own) \
             SELECT tenant_id, id, $3, $4 FROM accounts WHERE tenant_id = $1 AND id = $2 \
             ON CONFLICT (tenant_id, account_id) DO UPDATE SET preset = $3, own = $4",
        )
        .bind(who.tenant.0)
        .bind(who.id)
        .bind(ways.preset().word())
        .bind(write_ways(ways))
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn keep(&self, e: &Entry) -> Result<()> {
        let mut tx = self.0.tenant(e.tenant).await?;
        // Whoever is gone meanwhile needs none.
        sqlx::query(
            "INSERT INTO notifications (tenant_id, id, account_id, kind, event, title, text, target, \
                                        at, listed, read_at, daily) \
             SELECT tenant_id, $3, id, $4, $5, $6, $7, $8, $9, $10, $11, $12 \
             FROM accounts WHERE tenant_id = $1 AND id = $2 \
             ON CONFLICT (tenant_id, account_id, event) DO NOTHING",
        )
        .bind(e.tenant.0)
        .bind(e.account)
        .bind(e.id)
        .bind(e.kind.word())
        .bind(&e.event)
        .bind(&e.title)
        .bind(&e.text)
        .bind(&e.target)
        .bind(e.at)
        .bind(e.listed)
        .bind(e.read_at)
        .bind(e.daily)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn entries(
        &self,
        who: Actor,
        kinds: &[Kind],
        only_new: bool,
        before: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<Entry>> {
        let kinds: Vec<&str> = kinds.iter().map(|k| k.word()).collect();
        let mut tx = self.0.tenant(who.tenant).await?;
        let sql = select(
            "WHERE tenant_id = $1 AND account_id = $2 AND listed AND kind = ANY ($3) \
             AND (NOT $4 OR read_at IS NULL) AND ($5::uuid IS NULL OR id < $5) \
             ORDER BY id DESC LIMIT $6",
        );
        let rows = sqlx::query(sql)
            .bind(who.tenant.0)
            .bind(who.id)
            .bind(kinds)
            .bind(only_new)
            .bind(before)
            .bind(limit)
            .fetch_all(tx.on())
            .await?;
        rows.iter()
            .filter_map(|row| read(who.tenant, row).transpose())
            .collect()
    }

    async fn count_new(&self, who: Actor) -> Result<i64> {
        let mut tx = self.0.tenant(who.tenant).await?;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM notifications \
             WHERE tenant_id = $1 AND account_id = $2 AND listed AND read_at IS NULL",
        )
        .bind(who.tenant.0)
        .bind(who.id)
        .fetch_one(tx.on())
        .await?;
        Ok(count)
    }

    async fn mark_read(&self, who: Actor, ids: &[Uuid], now: Time) -> Result<()> {
        let mut tx = self.0.tenant(who.tenant).await?;
        sqlx::query(
            "UPDATE notifications SET read_at = $4 \
             WHERE tenant_id = $1 AND account_id = $2 AND id = ANY ($3) AND listed AND read_at IS NULL",
        )
        .bind(who.tenant.0)
        .bind(who.id)
        .bind(ids)
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn mark_read_until(&self, who: Actor, last: Uuid, now: Time) -> Result<()> {
        let mut tx = self.0.tenant(who.tenant).await?;
        sqlx::query(
            "UPDATE notifications SET read_at = $4 \
             WHERE tenant_id = $1 AND account_id = $2 AND id <= $3 AND listed AND read_at IS NULL",
        )
        .bind(who.tenant.0)
        .bind(who.id)
        .bind(last)
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn for_the_day(&self, t: TenantId, before: Time) -> Result<Vec<(Uuid, Vec<Entry>)>> {
        let mut tx = self.0.tenant(t).await?;
        let sql = select("WHERE tenant_id = $1 AND daily AND at < $2 ORDER BY id");
        let rows = sqlx::query(sql)
            .bind(t.0)
            .bind(before)
            .fetch_all(tx.on())
            .await?;
        let mut all: BTreeMap<Uuid, Vec<Entry>> = BTreeMap::new();
        for row in &rows {
            if let Some(e) = read(t, row)? {
                all.entry(e.account).or_default().push(e);
            }
        }
        Ok(all.into_iter().collect())
    }

    async fn told_the_day(&self, who: Actor, before: Time) -> Result<()> {
        let mut tx = self.0.tenant(who.tenant).await?;
        // What is not listed was only there for this mail.
        for sql in [
            "DELETE FROM notifications \
             WHERE tenant_id = $1 AND account_id = $2 AND daily AND at < $3 AND NOT listed",
            "UPDATE notifications SET daily = false \
             WHERE tenant_id = $1 AND account_id = $2 AND daily AND at < $3",
        ] {
            sqlx::query(sql)
                .bind(who.tenant.0)
                .bind(who.id)
                .bind(before)
                .execute(tx.on())
                .await?;
        }
        tx.commit().await
    }

    async fn forget(&self, t: TenantId, before: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query("DELETE FROM notifications WHERE tenant_id = $1 AND at < $2")
            .bind(t.0)
            .bind(before)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }
}

fn select(which: &'static str) -> AssertSqlSafe<String> {
    AssertSqlSafe(format!("SELECT {COLUMNS} FROM notifications {which}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    use idp_core::kernel::{Duration, Origin};
    use idp_core::notification::{Filter, KEPT, News, PAGE, Service, Waiting, Waits};

    use idp_core::notification::Programs as _;

    use super::*;
    use crate::db::testdb;
    use crate::secrets::digest;

    /// Minutes since noon of a day.
    static NOW: AtomicI64 = AtomicI64::new(0);

    fn now() -> Time {
        let noon = Time::UNIX_EPOCH + Duration::days(20_000) + Duration::hours(12);
        noon + Duration::minutes(NOW.load(Ordering::SeqCst))
    }

    #[derive(Default)]
    struct Open(Mutex<Vec<Waiting>>);

    #[async_trait]
    impl Waits for Open {
        async fn waiting(&self, _: Actor) -> Result<Vec<Waiting>> {
            Ok(self.0.lock().unwrap().clone())
        }
    }

    fn news(kind: Kind, title: &str) -> News {
        News {
            kind,
            event: None,
            title: title.into(),
            text: "Text".into(),
            target: "/account".into(),
        }
    }

    async fn person(db: &Db, t: TenantId) -> Actor {
        let id = Uuid::now_v7();
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query(
            "INSERT INTO accounts (tenant_id, id, version, state, name, is_admin, created_at) \
             VALUES ($1, $2, 1, 'active', 'Ada', false, now())",
        )
        .bind(t.0)
        .bind(id)
        .execute(tx.on())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Actor { tenant: t, id }
    }

    /// Which programs somebody uses, and what they can be asked.
    #[tokio::test]
    async fn programs_of_somebody() {
        testdb::with(async |db| {
            let (a, b) = (testdb::tenant(&db, "a").await, testdb::tenant(&db, "b").await);
            let (ada, bob) = (person(&db, a).await, person(&db, a).await);
            let s = Store(db.clone());
            let mut tx = db.tenant(a).await.unwrap();
            for (id, everybody) in [("wiki", true), ("Archive", true), ("closed", false)] {
                for sql in [
                    "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                          algorithm, proof, pkce_optional, created_at, icon) \
                     VALUES ($1, $2, 1, $2, '{wiki://back,https://wiki.test:8443/a/back}', '{}', $4, 'ES256', \
                             'key', false, now(), 'book' || left($3::text, 0))",
                    "INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since) \
                     SELECT $1, $2, $3, CASE WHEN $4 THEN '{openid,email}'::text[] ELSE '{}' END, now()",
                ] {
                    sqlx::query(sql)
                        .bind(a.0)
                        .bind(id)
                        .bind(ada.id)
                        .bind(everybody)
                        .execute(tx.on())
                        .await
                        .unwrap();
                }
            }
            tx.commit().await.unwrap();

            let used = async |who| s.used_by(who).await.unwrap();
            let ids = |all: &[Program]| all.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
            let all = used(ada).await;
            assert_eq!(ids(&all), ["Archive", "wiki"], "not where they may not go any more");
            assert_eq!(all[1].home.as_deref(), Some("https://wiki.test:8443"));
            assert!(all.iter().all(|p| !p.can_be_asked && !p.takes_address));
            let elsewhere = Actor { tenant: b, id: ada.id };
            for who in [bob, elsewhere] {
                assert!(used(who).await.is_empty());
            }

            let now = Time::UNIX_EPOCH;
            s.heard(a, "wiki", true, now).await.unwrap();
            // Another tenant has no such program, and one that is gone needs none.
            s.heard(b, "wiki", false, now).await.unwrap();
            assert!(used(ada).await[1].can_be_asked);
            s.heard(a, "wiki", false, now).await.unwrap();
            assert!(!used(ada).await[1].can_be_asked);

            assert_eq!(s.language(ada).await.unwrap(), None);
            let mut tx = db.tenant(a).await.unwrap();
            for sql in [
                "UPDATE accounts SET language = 'de' WHERE id = $1",
                "INSERT INTO streams (tenant_id, client_id, id, last, opened_at, asked_at) \
                 SELECT tenant_id, 'wiki', id, 0, now(), now() FROM accounts WHERE id = $1",
                "INSERT INTO addresses (tenant_id, id, account_id, email, confirmed_at, is_primary) \
                 SELECT tenant_id, id, id, 'ada@id.test', now(), true FROM accounts WHERE id = $1",
                "INSERT INTO program_addresses (tenant_id, client_id, account_id, address_id) \
                 SELECT tenant_id, 'wiki', id, id FROM accounts WHERE id = $1",
            ] {
                sqlx::query(sql).bind(ada.id).execute(tx.on()).await.unwrap();
            }
            tx.commit().await.unwrap();
            assert_eq!(s.language(ada).await.unwrap().as_deref(), Some("de"));
            assert_eq!(s.language(elsewhere).await.unwrap(), None);
            // One that hears of changes: the other has no stream.
            let all = used(ada).await;
            let takes: Vec<_> = all.iter().map(|p| (p.takes_address, p.address)).collect();
            assert_eq!(takes, [(false, None), (true, Some(ada.id))]);
        })
        .await;
    }

    fn titles(all: &[Entry]) -> Vec<&str> {
        all.iter().map(|e| e.title.as_str()).collect()
    }

    /// One test: the clock is one for all.
    #[tokio::test]
    async fn the_list_and_the_mail_of_the_day() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let ada = person(&db, t).await;
            let open = Arc::new(Open::default());
            let s = Service {
                store: Arc::new(Store(db.clone())),
                waits: open.clone(),
                hash: digest,
                now,
                new_id: Uuid::now_v7,
            };
            let by = Origin::person(ada.id, "::1");
            let tell = async |kind, title: &str| {
                let way = s.ways(ada).await.unwrap().way(kind);
                s.keep(ada, &news(kind, title), way).await.unwrap();
                way.mail
            };
            let list = async |f: Filter| {
                let (all, more) = s.entries(ada, f, None).await.unwrap();
                assert!(!more);
                let all = all.into_iter().map(|e| (e.title, e.read_at.is_some()));
                all.collect::<Vec<_>>()
            };

            // Whoever chose nothing: a key can wait, a password cannot.
            assert_eq!(tell(Kind::Account, "password").await, Mail::AtOnce);
            assert_eq!(tell(Kind::Keys, "key").await, Mail::Daily);
            assert_eq!(tell(Kind::Stands, "backup").await, Mail::AtOnce);
            assert_eq!(tell(Kind::Asks, "wish").await, Mail::AtOnce);
            let new = |title: &str| (title.to_owned(), false);
            let read = |title: &str| (title.to_owned(), true);
            let all = Filter::default();
            assert_eq!(
                list(all).await,
                [new("backup"), new("key"), new("password")]
            );
            let administration = |a| Filter {
                administration: Some(a),
                ..all
            };
            assert_eq!(list(administration(true)).await, [new("backup")]);
            assert_eq!(
                list(administration(false)).await,
                [new("key"), new("password")]
            );
            assert_eq!(s.count(ada).await.unwrap(), 3);

            // A wish is on top as long as it waits, and not in the list.
            let wish = Waiting {
                id: Uuid::now_v7(),
                kind: Kind::Asks,
                title: "wish".into(),
                text: String::new(),
                target: String::new(),
                at: now(),
            };
            open.0.lock().unwrap().push(wish.clone());
            assert_eq!(s.count(ada).await.unwrap(), 4);

            // What came after the page was loaded stays new.
            let (entries, _) = s.entries(ada, all, None).await.unwrap();
            tell(Kind::Answers, "answer").await;
            s.mark_read(ada, &[entries[2].id]).await.unwrap();
            assert_eq!(
                s.count(ada).await.unwrap(),
                4,
                "answer, backup, key, the wish"
            );
            s.mark_read_until(ada, entries[0].id).await.unwrap();
            assert_eq!(s.count(ada).await.unwrap(), 2);
            let only_new = Filter {
                only_new: true,
                ..all
            };
            assert_eq!(list(only_new).await, [new("answer")]);

            // The hour strikes the next morning. The key comes although it was
            // read: somebody else may have done that.
            assert!(s.due(t).await.unwrap().is_empty());
            let daily = Way {
                listed: false,
                mail: Mail::Daily,
                address: Some(Uuid::from_u128(7)),
            };
            for kind in [Kind::Asks, Kind::Answers] {
                s.choose(ada, &by, kind, daily).await.unwrap();
            }
            tell(Kind::Asks, "another wish").await;
            tell(Kind::Answers, "another answer").await;
            assert_eq!(
                s.waiting(ada).await.unwrap(),
                [],
                "they do not want to see it"
            );
            NOW.store(18 * 60 + 1, Ordering::SeqCst);
            tell(Kind::Keys, "too late").await;
            for _ in 0..2 {
                // Until somebody says that it is told.
                let due = s.due(t).await.unwrap();
                assert_eq!(due.len(), 1);
                let told = due[0].entries.iter();
                let told: Vec<_> = told.map(|(to, e)| (*to, e.title.as_str())).collect();
                let seven = Some(Uuid::from_u128(7));
                assert_eq!(
                    told,
                    [
                        (None, "key"),
                        (seven, "another wish"),
                        (seven, "another answer")
                    ]
                );
            }
            // Meanwhile the wish has its answer.
            open.0.lock().unwrap().clear();
            let due = s.due(t).await.unwrap();
            assert_eq!(due[0].entries.len(), 2);
            s.told(t, &due[0]).await.unwrap();
            assert!(s.due(t).await.unwrap().is_empty());
            assert_eq!(
                list(all).await,
                [
                    new("too late"),
                    new("answer"),
                    read("backup"),
                    read("key"),
                    read("password")
                ],
                "what was only for the mail is gone"
            );

            // The choice is in the log, and in the database as it was.
            let mut tx = db.tenant(t).await.unwrap();
            let log =
                "SELECT after FROM audit WHERE action = 'notifications.choose' ORDER BY number";
            let log: Vec<String> = sqlx::query_scalar(log).fetch_all(tx.on()).await.unwrap();
            drop(tx);
            let address = Uuid::from_u128(7);
            assert_eq!(
                log[1],
                format!("answers: not listed, mail daily, address:{address}")
            );
            let ways = s.ways(ada).await.unwrap();
            assert_eq!(ways.way(Kind::Answers), daily);
            assert_eq!(ways.way(Kind::Keys).mail, Mail::Daily);
            assert_eq!(ways.preset(), Preset::Own);

            // Two processes notice the same.
            let late = News {
                event: Some("late".into()),
                ..news(Kind::Stands, "disk")
            };
            let way = ways.way(Kind::Stands);
            for _ in 0..2 {
                s.keep(ada, &late, way).await.unwrap();
            }
            assert_eq!(s.count(ada).await.unwrap(), 3);

            // Page by page.
            for n in 0..PAGE {
                tell(Kind::Keys, &format!("{n}")).await;
            }
            let (first, more) = s.entries(ada, all, None).await.unwrap();
            assert_eq!((first.len(), more), (PAGE, true));
            let last = first.last().unwrap().id;
            let (rest, more) = s.entries(ada, all, Some(last)).await.unwrap();
            assert_eq!(titles(&rest)[..2], ["disk", "too late"]);
            assert_eq!((rest.len(), more), (6, false));

            // Nobody else sees any of it, in no tenant.
            let eve = person(&db, t).await;
            let b = testdb::tenant(&db, "b").await;
            let elsewhere = Actor {
                tenant: b,
                id: ada.id,
            };
            for other in [eve, elsewhere] {
                assert_eq!(s.count(other).await.unwrap(), 0);
                assert!(s.entries(other, all, None).await.unwrap().0.is_empty());
                assert_eq!(s.ways(other).await.unwrap(), Ways::default());
                s.mark_read(other, &[first[0].id]).await.unwrap();
                s.mark_read_until(other, first[0].id).await.unwrap();
                s.store.told_the_day(other, now()).await.unwrap();
            }
            s.store
                .save_ways(elsewhere, &ways, &by.note(now(), "x", "account", ada.id))
                .await
                .unwrap();
            assert_eq!(s.ways(elsewhere).await.unwrap(), Ways::default());
            s.keep(elsewhere, &news(Kind::Keys, "x"), way)
                .await
                .unwrap();
            assert!(
                s.store
                    .for_the_day(b, now() + KEPT)
                    .await
                    .unwrap()
                    .is_empty()
            );
            s.store.forget(b, now() + KEPT).await.unwrap();
            assert_eq!(
                s.count(ada).await.unwrap(),
                3 + i64::try_from(PAGE).unwrap()
            );

            // After 90 days it is over.
            NOW.fetch_add(91 * 24 * 60, Ordering::SeqCst);
            s.tidy(t).await.unwrap();
            assert_eq!(s.count(ada).await.unwrap(), 0);
        })
        .await;
    }
}
