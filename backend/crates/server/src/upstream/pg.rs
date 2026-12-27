//! Stores the upstreams of tenants; their secrets are sealed.

use std::sync::Arc;

use idp_core::kernel::{Kind, Note, Result, TenantId, Uuid, async_trait, refusal};
use idp_core::upstream::{self, Upstream};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::db::Db;
use crate::seal::{Keys, Place};

pub struct Store {
    pub db: Db,
    pub keys: Arc<Keys>,
}

fn place(tenant: TenantId, row: Uuid) -> Place {
    Place {
        tenant,
        what: "upstreams.client_secret",
        row,
    }
}

impl Store {
    fn read(&self, t: TenantId, row: &PgRow) -> Result<Upstream> {
        let id = row.try_get("id")?;
        let sealed: Vec<u8> = row.try_get("client_secret")?;
        Ok(Upstream {
            tenant: t,
            id,
            issuer: row.try_get("issuer")?,
            client_id: row.try_get("client_id")?,
            client_secret: String::from_utf8(self.keys.open(place(t, id), &sealed)?)?,
        })
    }
}

#[async_trait]
impl upstream::Store for Store {
    async fn all(&self, t: TenantId) -> Result<Vec<(Upstream, i64)>> {
        let mut tx = self.db.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT u.*, (SELECT count(DISTINCT account_id) FROM upstream_links l \
                          WHERE l.tenant_id = u.tenant_id AND l.upstream_id = u.id) AS people \
             FROM upstreams u WHERE tenant_id = $1 ORDER BY id",
        )
        .bind(t.0)
        .fetch_all(tx.on())
        .await?;
        let rows = rows.iter();
        rows.map(|row| Ok((self.read(t, row)?, row.try_get("people")?)))
            .collect()
    }

    async fn by_id(&self, t: TenantId, id: Uuid) -> Result<Option<Upstream>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM upstreams WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| self.read(t, &row)).transpose()
    }

    async fn save(&self, u: &Upstream, note: &Note) -> Result<()> {
        let secret = self
            .keys
            .seal(place(u.tenant, u.id), u.client_secret.as_bytes())?;
        let mut tx = self.db.tenant(u.tenant).await?;
        let saved = sqlx::query(
            "INSERT INTO upstreams (tenant_id, id, issuer, client_id, client_secret) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant_id, id) DO UPDATE SET client_id = $4, client_secret = $5",
        )
        .bind(u.tenant.0)
        .bind(u.id)
        .bind(&u.issuer)
        .bind(&u.client_id)
        .bind(secret)
        .execute(tx.on())
        .await;
        match saved {
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                return Err(refusal(
                    Kind::Conflict,
                    "somebody else set this up in the meantime; load it again",
                ));
            }
            saved => saved.map(drop)?,
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn remove(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        sqlx::query("DELETE FROM upstreams WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await?;
        tx.note(note).await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::{Origin, Time};
    use idp_core::upstream::{Known, Service};

    use super::*;
    use crate::db::testdb;

    struct Nobody;

    #[async_trait]
    impl upstream::Client for Nobody {
        async fn address(
            &self,
            u: &Upstream,
            _: &str,
            _: &str,
            _: &upstream::Question,
        ) -> Result<String> {
            Ok(u.client_secret.clone())
        }
        async fn claims(
            &self,
            _: &Upstream,
            _: &str,
            _: &upstream::Question,
            _: &str,
        ) -> Result<Option<upstream::Claims>> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn each_tenant_has_its_own_and_no_secret_lies_open() {
        testdb::with(async |db| {
            let (a, b) = (
                testdb::tenant(&db, "a").await,
                testdb::tenant(&db, "b").await,
            );
            let issuer = "https://google.test";
            let s = Service {
                known: vec![Known {
                    name: "Google".into(),
                    issuer: issuer.into(),
                }],
                store: Arc::new(Store {
                    db: db.clone(),
                    keys: Arc::new(Keys::parse(&Keys::new_line()).unwrap()),
                }),
                client: Arc::new(Nobody),
                new_token: || "token".into(),
                now: || Time::UNIX_EPOCH,
                new_id: Uuid::now_v7,
            };
            let me = Origin::command();
            let other = s.set(a, &me, "https://evil.test", ("id", "s")).await;
            assert_eq!(other.unwrap_err().kind(), Some(Kind::NotFound), "T26");
            let without = s.set(a, &me, issuer, ("id", "")).await;
            assert_eq!(without.unwrap_err().kind(), Some(Kind::Invalid));
            s.set(a, &me, issuer, (" id ", "very-secret"))
                .await
                .unwrap();
            // An empty secret keeps the one there is.
            s.set(a, &me, issuer, ("id-2", "")).await.unwrap();
            let [(id, name)] = &s.usable(a).await.unwrap()[..] else {
                panic!("there is one")
            };
            assert_eq!(name, "Google");
            let (secret, _) = s.ask(a, *id, "", "").await.unwrap();
            assert_eq!(secret, "very-secret");
            let settings = s.settings(a).await.unwrap();
            assert_eq!(settings[0].used, Some((*id, "id-2".into(), 0)));

            assert!(s.usable(b).await.unwrap().is_empty());
            assert_eq!(s.settings(b).await.unwrap()[0].used, None);
            assert!(s.ask(b, *id, "", "").await.is_err());
            assert!(s.remove(b, &me, *id).await.is_err());

            let mut tx = db.tenant(a).await.unwrap();
            let dump: String = sqlx::query_scalar(
                "SELECT string_agg(u::text, '') || (SELECT string_agg(l::text, '') FROM audit l) \
                 FROM upstreams u",
            )
            .fetch_one(tx.on())
            .await
            .unwrap();
            assert!(dump.contains("id-2") && !dump.contains("very-secret"));
            drop(tx);
            s.remove(a, &me, *id).await.unwrap();
            assert!(s.usable(a).await.unwrap().is_empty());
        })
        .await;
    }
}
