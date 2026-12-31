//! Stores tenants. Their tables belong to no tenant: they say which one a
//! request is for.

use idp_core::kernel::{Kind, Note, Result, TenantId, async_trait, refusal};
use idp_core::tenant::{self, Side, Tenant};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::db::Db;

pub struct Store(pub Db);

fn read(row: &PgRow) -> Result<Tenant> {
    Ok(Tenant {
        id: TenantId(row.try_get("id")?),
        name: row.try_get("name")?,
        host: row.try_get("host")?,
        internal_host: row.try_get("internal_host")?,
        open_sign_up: row.try_get("open_sign_up")?,
        programs_may_ask: row.try_get("programs_may_ask")?,
        gather_minutes: row.try_get("gather_minutes")?,
        created_at: row.try_get("created_at")?,
    })
}

#[async_trait]
impl tenant::Store for Store {
    async fn insert(&self, t: &Tenant, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(t.id).await?;
        sqlx::query("INSERT INTO tenants (id, name, created_at) VALUES ($1, $2, $3)")
            .bind(t.id.0)
            .bind(&t.name)
            .bind(t.created_at)
            .execute(tx.on())
            .await?;
        let hosts = [(Some(&t.host), false), (t.internal_host.as_ref(), true)];
        for (host, internal) in hosts {
            let Some(host) = host else { continue };
            let added = sqlx::query(
                "INSERT INTO tenant_hosts (host, tenant_id, internal) VALUES ($1, $2, $3)",
            )
            .bind(host)
            .bind(t.id.0)
            .bind(internal)
            .execute(tx.on())
            .await;
            match added {
                Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                    return Err(refusal(
                        Kind::Exists,
                        format!("there is already a tenant with the host {host}"),
                    ));
                }
                added => added.map(drop)?,
            }
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn by_host(&self, host: &str) -> Result<Option<(Tenant, Side)>> {
        let row = sqlx::query(
            "SELECT t.id, t.name, t.open_sign_up, t.programs_may_ask, t.gather_minutes, t.created_at, h.internal, \
                    (SELECT host FROM tenant_hosts WHERE tenant_id = t.id AND NOT internal) AS host, \
                    (SELECT host FROM tenant_hosts WHERE tenant_id = t.id AND internal) AS internal_host \
             FROM tenant_hosts h JOIN tenants t ON t.id = h.tenant_id WHERE h.host = $1",
        )
        .bind(host)
        .fetch_optional(self.0.no_tenant())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let side = if row.try_get("internal")? {
            Side::Internal
        } else {
            Side::Public
        };
        Ok(Some((read(&row)?, side)))
    }

    async fn by_id(&self, id: TenantId) -> Result<Option<Tenant>> {
        let row = sqlx::query(
            "SELECT id, name, open_sign_up, programs_may_ask, gather_minutes, created_at, \
                    (SELECT host FROM tenant_hosts WHERE tenant_id = t.id AND NOT internal) AS host, \
                    (SELECT host FROM tenant_hosts WHERE tenant_id = t.id AND internal) AS internal_host \
             FROM tenants t WHERE id = $1",
        )
        .bind(id.0)
        .fetch_optional(self.0.no_tenant())
        .await?;
        row.map(|row| read(&row)).transpose()
    }

    async fn save(&self, t: &Tenant, notes: &[Note]) -> Result<()> {
        let mut tx = self.0.tenant(t.id).await?;
        let sql = "UPDATE tenants SET name = $2, open_sign_up = $3, programs_may_ask = $4, gather_minutes = $5 \
                   WHERE id = $1";
        sqlx::query(sql)
            .bind(t.id.0)
            .bind(&t.name)
            .bind(t.open_sign_up)
            .bind(t.programs_may_ask)
            .bind(t.gather_minutes)
            .execute(tx.on())
            .await?;
        for note in notes {
            tx.note(note).await?;
        }
        tx.commit().await
    }

    async fn all(&self) -> Result<Vec<TenantId>> {
        let ids = sqlx::query_scalar("SELECT id FROM tenants ORDER BY id")
            .fetch_all(self.0.no_tenant())
            .await?;
        Ok(ids.into_iter().map(TenantId).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use idp_core::kernel::{Origin, Time, Uuid};
    use idp_core::tenant::Service;

    use super::*;
    use crate::db::testdb;

    #[tokio::test]
    async fn the_host_alone_chooses() {
        testdb::with(async |db| {
            let s = Service {
                store: Arc::new(Store(db)),
                now: || Time::UNIX_EPOCH,
                new_id: Uuid::now_v7,
            };
            let me = Origin::command();
            let a = s.create(&me, "ID.a.test", Some("id.internal"), "A");
            let a = a.await.unwrap();
            let b = s.create(&me, "id.b.test", None, "B").await.unwrap();
            for (host, expected) in [
                ("id.a.test", Some((a.clone(), Side::Public))),
                ("ID.A.TEST", Some((a.clone(), Side::Public))),
                ("id.internal", Some((a.clone(), Side::Internal))),
                ("id.b.test", Some((b.clone(), Side::Public))),
                ("a.test", None),
                ("id.a.test:8443", None),
                ("", None),
            ] {
                assert_eq!(s.find(host).await.unwrap(), expected, "{host:?}");
            }
            assert_eq!(s.all().await.unwrap(), [a.id, b.id]);
            assert!(s.named("id.internal").await.is_err());

            let changed = s.change(a.id, &me, " Family ", true, false, 5).await;
            changed.unwrap();
            for minutes in [-1, 11] {
                let e = s.change(a.id, &me, "A", true, false, minutes).await;
                assert_eq!(e.unwrap_err().kind(), Some(Kind::Invalid), "{minutes}");
            }
            let (now, _) = s.find("id.a.test").await.unwrap().unwrap();
            assert_eq!((now.name.as_str(), now.open_sign_up), ("Family", true));
            assert!(a.programs_may_ask && !now.programs_may_ask);
            assert_eq!((a.gather_minutes, now.gather_minutes), (3, 5));
            assert_eq!(s.by_id(b.id).await.unwrap(), b);

            // A host is one thing only, and a refused tenant leaves nothing.
            for (host, internal) in [
                ("id.a.test", None),
                ("id.internal", None),
                ("id.c.test", Some("id.b.test")),
            ] {
                let e = s.create(&me, host, internal, "C").await.unwrap_err();
                assert_eq!(e.kind(), Some(Kind::Exists), "{host}");
            }
            assert!(s.create(&me, "x.test", Some("x.test"), "C").await.is_err());
            assert_eq!(s.all().await.unwrap().len(), 2);
        })
        .await;
    }
}
