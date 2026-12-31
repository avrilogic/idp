//! Changes the sealing key: everything that is sealed with an older one is
//! sealed again with the first of the file (docu/operations.md, "Keys"). This
//! is the one place that knows every sealed column.

use std::collections::BTreeSet;

use idp_core::kernel::{Kind, Result, TenantId, Uuid, refusal};
use sqlx::AssertSqlSafe;

use crate::db::{Db, PROOF};
use crate::inside::CA_KEY;
use crate::seal::{Keys, Place};

/// A sealed column: table, column, and what it is bound to.
const SEALED: &[(&str, &str, &str)] = &[
    ("accounts", "password", "accounts.password"),
    ("accounts", "app_seed", "accounts.app_seed"),
    ("accounts", "recovery", "accounts.recovery"),
    ("mail_codes", "code", "mail_codes.code"),
    ("mails", "letter", "mails.letter"),
    ("requests", "offered_hash", "requests.offered_hash"),
    ("signing_keys", "private", "signing_keys.private"),
    ("upstreams", "client_secret", "upstreams.client_secret"),
];

/// The same in the one row about the database as a whole.
const SHARED: &[(&str, Place)] = &[("proof", PROOF), ("ca_key", CA_KEY)];

/// Rounds until nothing old is left. Whoever still writes with an older key
/// is a service that was not started again.
const ROUNDS: usize = 3;

async fn tenants(db: &Db) -> Result<Vec<TenantId>> {
    let all = sqlx::query_scalar("SELECT id FROM tenants ORDER BY id");
    let all: Vec<Uuid> = all.fetch_all(db.no_tenant()).await?;
    Ok(all.into_iter().map(TenantId).collect())
}

/// Asks for the ids of keys. The format is in seal.rs: 1, the length of the id,
/// the id.
fn id_of(table: &str, column: &str, which: &str) -> String {
    format!(
        "SELECT DISTINCT substring({column} FROM 3 FOR get_byte({column}, 1)) FROM {table} \
         WHERE {which} AND {column} IS NOT NULL"
    )
}

/// The ids of the keys that something is sealed with.
async fn used(db: &Db) -> Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    for (column, _) in SHARED {
        let ids = sqlx::query_scalar(AssertSqlSafe(id_of("installation", column, "true")));
        let ids: Vec<Vec<u8>> = ids.fetch_all(db.no_tenant()).await?;
        found.extend(
            ids.iter()
                .map(|id| String::from_utf8_lossy(id).into_owned()),
        );
    }
    for t in tenants(db).await? {
        let mut tx = db.tenant(t).await?;
        for (table, column, _) in SEALED {
            let ids = sqlx::query_scalar(AssertSqlSafe(id_of(table, column, "tenant_id = $1")));
            let ids: Vec<Vec<u8>> = ids.bind(t.0).fetch_all(tx.on()).await?;
            found.extend(
                ids.iter()
                    .map(|id| String::from_utf8_lossy(id).into_owned()),
            );
        }
    }
    Ok(found)
}

/// Refuses to start without a key that something is sealed with (FR-073).
pub async fn check(db: &Db, keys: &Keys) -> Result<()> {
    let missing: Vec<String> = used(db)
        .await?
        .into_iter()
        .filter(|id| !keys.has(id))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(refusal(
        Kind::Precondition,
        format!(
            "IDP_SEALING_KEY_FILE lacks the key {}, which still seals something; put its line back and \
             run `idp seal rotate` before you take it out",
            missing.join(", ")
        ),
    ))
}

/// Seals everything with the first key and returns how many values that were.
pub async fn rotate(db: &Db, keys: &Keys) -> Result<usize> {
    let mut count = 0;
    for _ in 0..ROUNDS {
        for t in tenants(db).await? {
            for column in SEALED {
                count += one(db, keys, t, *column).await?;
            }
        }
        for (column, place) in SHARED {
            count += shared(db, keys, column, *place).await?;
        }
        if used(db).await?.iter().all(|id| id == keys.first()) {
            return Ok(count);
        }
    }
    Err(refusal(
        Kind::Precondition,
        "something still seals with an older key: start idp again with the new file, then run this once more",
    ))
}

async fn shared(db: &Db, keys: &Keys, column: &str, place: Place) -> Result<usize> {
    let sql = format!("SELECT {column} FROM installation WHERE {column} IS NOT NULL");
    let old: Option<Vec<u8>> = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_optional(db.no_tenant())
        .await?;
    let Some(old) = old.filter(|old| !keys.is_newest(old)) else {
        return Ok(0);
    };
    let sql = format!("UPDATE installation SET {column} = $1 WHERE {column} = $2");
    sqlx::query(AssertSqlSafe(sql))
        .bind(keys.seal(place, &keys.open(place, &old)?)?)
        .bind(old)
        .execute(db.no_tenant())
        .await?;
    Ok(1)
}

async fn one(
    db: &Db,
    keys: &Keys,
    tenant: TenantId,
    (table, column, what): (&str, &str, &'static str),
) -> Result<usize> {
    let mut tx = db.tenant(tenant).await?;
    let all = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id, {column} FROM {table} WHERE tenant_id = $1 AND {column} IS NOT NULL"
    )));
    let all: Vec<(Uuid, Vec<u8>)> = all.bind(tenant.0).fetch_all(tx.on()).await?;
    let mut count = 0;
    for (row, old) in all {
        if keys.is_newest(&old) {
            continue;
        }
        let place = Place { tenant, what, row };
        let new = keys.seal(place, &keys.open(place, &old)?)?;
        // Whoever wrote it meanwhile has sealed it anew.
        let done = sqlx::query(AssertSqlSafe(format!(
            "UPDATE {table} SET {column} = $3 WHERE tenant_id = $1 AND id = $2 AND {column} = $4"
        )));
        let done = done.bind(tenant.0).bind(row).bind(new).bind(old);
        done.execute(tx.on()).await?;
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testdb;
    use crate::inside::ca_certificate;

    /// Bytes that are not sealed: hashes, and what a device calls its key.
    const OTHERS: &str = "access_tokens.token agent_codes.code agent_requests.browser agent_requests.request \
         agent_tokens.parent agent_tokens.token agents.old_secret agents.secret attempts.act \
         attempts.browser audit_seals.hash bundles.hash client_secrets.hash codes.code failures.who invitations.token \
         known_browsers.browser mail_codes.link mails.event mails.name notifications.event outposts.line \
         outposts.told pairings.key passkeys.credential_id photos.data program_tokens.token requests.browser \
         requests.reference seen_assertions.assertion sessions.token";

    /// A new column of bytes belongs to one of the two lists.
    #[tokio::test]
    async fn no_sealed_column_is_forgotten() {
        testdb::with(async |db| {
            let all: Vec<String> = sqlx::query_scalar(
                "SELECT table_name || '.' || column_name FROM information_schema.columns \
                 WHERE table_schema = current_schema() AND data_type = 'bytea' \
                   AND table_name <> '_sqlx_migrations'",
            )
            .fetch_all(db.no_tenant())
            .await
            .unwrap();
            let known = SEALED
                .iter()
                .map(|(table, column, _)| format!("{table}.{column}"));
            let shared = SHARED
                .iter()
                .map(|(column, _)| format!("installation.{column}"));
            let known: BTreeSet<String> = known
                .chain(shared)
                .chain(OTHERS.split_whitespace().map(str::to_owned))
                .collect();
            assert_eq!(all.into_iter().collect::<BTreeSet<_>>(), known);
        })
        .await;
    }

    #[tokio::test]
    async fn the_old_key_can_go() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let (old, new) = (Keys::new_line(), Keys::new_line());
            let [only_old, both, only_new] =
                [old.clone(), format!("{new}\n{old}"), new].map(|k| Keys::parse(&k).unwrap());
            let row = Uuid::now_v7();
            let place = Place {
                tenant: t,
                what: "upstreams.client_secret",
                row,
            };
            db.check_key(&only_old).await.unwrap();
            let ca = ca_certificate(&db, &only_old).await.unwrap();
            let mut tx = db.tenant(t).await.unwrap();
            let added = sqlx::query(
                "INSERT INTO upstreams (tenant_id, id, issuer, client_id, client_secret) \
                 VALUES ($1, $2, '', '', $3)",
            );
            let sealed = only_old.seal(place, b"secret").unwrap();
            let added = added.bind(t.0).bind(row).bind(sealed).execute(tx.on());
            added.await.unwrap();
            tx.commit().await.unwrap();

            let refused = check(&db, &only_new).await.unwrap_err();
            assert_eq!(refused.kind(), Some(Kind::Precondition));
            check(&db, &both).await.unwrap();
            // The secret, the proof and the key of the CA.
            assert_eq!(rotate(&db, &both).await.unwrap(), 3);
            assert_eq!(rotate(&db, &both).await.unwrap(), 0);
            check(&db, &only_new).await.unwrap();
            db.check_key(&only_new).await.unwrap();
            assert_eq!(ca_certificate(&db, &only_new).await.unwrap(), ca);
            let mut tx = db.tenant(t).await.unwrap();
            let sealed = sqlx::query_scalar("SELECT client_secret FROM upstreams");
            let sealed: Vec<u8> = sealed.fetch_one(tx.on()).await.unwrap();
            assert_eq!(only_new.open(place, &sealed).unwrap(), b"secret");
        })
        .await;
    }
}
