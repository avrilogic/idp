//! Seals the audit log. Once a minute the new entries get a hash over
//! themselves and the seal before. Whoever changes an old entry has to change
//! every seal after it, and those are copied off the machine.
//!
//! Not a chain from entry to entry: every sign-in would wait for the one
//! before.

use idp_core::audit::{self, Entry, Search};
use idp_core::kernel::{By, Origin, Result, TenantId, Time, Uuid, async_trait};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::db::{Db, Tx};

pub struct Store(pub Db);

#[async_trait]
impl audit::Store for Store {
    async fn entries(&self, t: TenantId, s: &Search, limit: i64) -> Result<Vec<Entry>> {
        let mut tx = self.0.tenant(t).await?;
        // The names come from the accounts of now; the log has none.
        let rows = sqlx::query(
            "SELECT l.number, l.at, l.actor_kind, l.actor, l.address, l.action, l.object, l.before, l.after, \
                    a.name AS by_name, o.name AS object_name, c.name AS program_name \
             FROM audit l \
             LEFT JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.actor \
             LEFT JOIN accounts o ON o.tenant_id = l.tenant_id AND 'account:' || o.id = l.object \
             LEFT JOIN clients c ON c.tenant_id = l.tenant_id AND 'client:' || c.id IN (l.object, l.after) \
             WHERE l.tenant_id = $1 AND ($2::uuid IS NULL OR l.actor = $2 OR l.object = 'account:' || $2) \
                   AND starts_with(l.action, $3) AND ($4::bigint IS NULL OR l.number < $4) \
             ORDER BY l.number DESC LIMIT $5",
        )
        .bind(t.0)
        .bind(s.about)
        .bind(&s.action)
        .bind(s.before)
        .bind(limit)
        .fetch_all(tx.on())
        .await?;
        rows.iter().map(entry).collect()
    }
}

fn entry(row: &PgRow) -> Result<Entry> {
    let actor: Option<Uuid> = row.try_get("actor")?;
    let by = match (row.try_get("actor_kind")?, actor) {
        ("person", Some(id)) => By::Person(id),
        ("command", _) => By::Command,
        ("clockwork", _) => By::Clockwork,
        _ => By::Stranger,
    };
    Ok(Entry {
        number: row.try_get("number")?,
        at: row.try_get("at")?,
        origin: Origin::new(by, row.try_get::<String, _>("address")?),
        action: row.try_get("action")?,
        object: row.try_get("object")?,
        before: row.try_get("before")?,
        after: row.try_get("after")?,
        by_name: row.try_get("by_name")?,
        object_name: row.try_get("object_name")?,
        program_name: row.try_get("program_name")?,
    })
}

/// Seals the entries since the last seal and returns how many there were.
pub async fn seal(db: &Db, t: TenantId, now: Time) -> Result<usize> {
    let mut tx = db.tenant(t).await?;
    tx.hold_audit().await?;
    let last =
        "SELECT up_to, hash FROM audit_seals WHERE tenant_id = $1 ORDER BY up_to DESC LIMIT 1";
    let last: Option<(i64, Vec<u8>)> = sqlx::query_as(last)
        .bind(t.0)
        .fetch_optional(tx.on())
        .await?;
    let (last, before) = last.unwrap_or_default();
    let entries = entries(&mut tx, last, i64::MAX).await?;
    let Some((up_to, _)) = entries.last() else {
        return Ok(0);
    };
    sqlx::query("INSERT INTO audit_seals (tenant_id, up_to, at, hash) VALUES ($1, $2, $3, $4)")
        .bind(t.0)
        .bind(up_to)
        .bind(now)
        .bind(hash(&before, &entries))
        .execute(tx.on())
        .await?;
    tx.commit().await?;
    Ok(entries.len())
}

/// Computes every seal again. Returns the number of entries they cover, or
/// the first seal that does not fit.
pub async fn check(db: &Db, t: TenantId) -> Result<std::result::Result<usize, i64>> {
    let mut tx = db.tenant(t).await?;
    let (mut last, mut before, mut count) = (0, Vec::new(), 0);
    for (up_to, sealed) in seals(&mut tx).await? {
        let entries = entries(&mut tx, last, up_to).await?;
        if hash(&before, &entries) != sealed {
            return Ok(Err(up_to));
        }
        (last, before) = (up_to, sealed);
        count += entries.len();
    }
    Ok(Ok(count))
}

async fn seals(tx: &mut Tx) -> Result<Vec<(i64, Vec<u8>)>> {
    let t = tx.tenant().0;
    Ok(
        sqlx::query_as("SELECT up_to, hash FROM audit_seals WHERE tenant_id = $1 ORDER BY up_to")
            .bind(t)
            .fetch_all(tx.on())
            .await?,
    )
}

/// The entries after one number up to another, each as one line of text.
async fn entries(tx: &mut Tx, after: i64, up_to: i64) -> Result<Vec<(i64, String)>> {
    let t = tx.tenant().0;
    let rows = sqlx::query(
        "SELECT number, at, actor_kind, actor, address, action, object, before, after FROM audit \
         WHERE tenant_id = $1 AND number > $2 AND number <= $3 ORDER BY number",
    )
    .bind(t)
    .bind(after)
    .bind(up_to)
    .fetch_all(tx.on())
    .await?;
    rows.iter().map(line).collect()
}

/// A list and not an object: its order is fixed, whatever serde_json does.
fn line(row: &PgRow) -> Result<(i64, String)> {
    let number: i64 = row.try_get("number")?;
    let at: Time = row.try_get("at")?;
    let text = json!([
        number,
        i64::try_from(at.unix_timestamp_nanos() / 1000)?,
        row.try_get::<String, _>("actor_kind")?,
        row.try_get::<Option<Uuid>, _>("actor")?
            .map(|id| id.to_string()),
        row.try_get::<String, _>("address")?,
        row.try_get::<String, _>("action")?,
        row.try_get::<String, _>("object")?,
        row.try_get::<Option<String>, _>("before")?,
        row.try_get::<Option<String>, _>("after")?,
    ]);
    Ok((number, text.to_string()))
}

/// JSON has no raw line break, so one per entry keeps them apart.
fn hash(before: &[u8], entries: &[(i64, String)]) -> Vec<u8> {
    let mut h = Sha256::new_with_prefix(before);
    for (_, line) in entries {
        h.update(line);
        h.update("\n");
    }
    h.finalize().to_vec()
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::Origin;

    use super::*;
    use crate::db::testdb;

    async fn write(db: &Db, t: TenantId) {
        let mut tx = db.tenant(t).await.unwrap();
        let note = Origin::command().note(Time::UNIX_EPOCH, "test", "x", Uuid::now_v7());
        tx.note(&note).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_changed_entry_breaks_the_seal() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let now = Time::UNIX_EPOCH;
            assert_eq!(seal(&db, t, now).await.unwrap(), 0);
            for _ in 0..3 {
                write(&db, t).await;
                write(&db, t).await;
                assert_eq!(seal(&db, t, now).await.unwrap(), 2);
            }
            assert_eq!(check(&db, t).await.unwrap(), Ok(6));

            // Somebody with the rights of the owner switches the guard off.
            let mut tx = db.tenant(t).await.unwrap();
            for sql in [
                "ALTER TABLE audit DISABLE TRIGGER insert_only",
                "UPDATE audit SET action = 'other' WHERE number = (SELECT max(number) - 2 FROM audit)",
            ] {
                sqlx::query(sql).execute(tx.on()).await.unwrap();
            }
            tx.commit().await.unwrap();
            assert!(check(&db, t).await.unwrap().is_err());
        })
        .await;
    }

    /// Numbers are given before the commit: sealing must not run past an
    /// entry that is still on its way.
    #[tokio::test]
    async fn no_entry_slips_below_a_seal() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let writers = (0..8).map(|_| {
                let db = db.clone();
                tokio::spawn(async move {
                    for _ in 0..15 {
                        write(&db, t).await;
                    }
                })
            });
            let writers: Vec<_> = writers.collect();
            let mut sealed = 0;
            while writers.iter().any(|w| !w.is_finished()) {
                sealed += seal(&db, t, Time::UNIX_EPOCH).await.unwrap();
            }
            for w in writers {
                w.await.unwrap();
            }
            sealed += seal(&db, t, Time::UNIX_EPOCH).await.unwrap();
            assert_eq!(sealed, 120);
            assert_eq!(check(&db, t).await.unwrap(), Ok(120));
        })
        .await;
    }
}
