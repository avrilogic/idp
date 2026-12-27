//! The database: opens it, applies the embedded migrations, and is the only
//! way to a transaction, which always belongs to one tenant.

use std::sync::LazyLock;
use std::time::Duration;

use idp_core::kernel::{By, Kind, Note, Result, TenantId, Uuid, refusal};
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgListener, PgPoolOptions};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use crate::seal::{Keys, Place};

#[derive(Clone)]
pub struct Db(PgPool);

/// A transaction of one tenant. Row level security hides everything else.
/// Dropped without `commit`, it leaves nothing behind.
pub struct Tx(Transaction<'static, Postgres>, TenantId);

/// Shows at the start whether the sealing key belongs to the database.
pub const PROOF: Place = Place {
    tenant: TenantId(Uuid::nil()),
    what: "installation.proof",
    row: Uuid::nil(),
};

/// Connects and brings the database up to date. An applied file of
/// migrations/ is never edited; a change is a new one.
pub async fn open(url: &str) -> Result<Db> {
    let db = connect_only(url).await?;
    db.migrate().await?;
    Ok(db)
}

/// Connects and leaves the database as it is.
pub async fn connect_only(url: &str) -> Result<Db> {
    let options: PgConnectOptions = url.parse().map_err(|_| {
        refusal(
            Kind::Invalid,
            "IDP_DATABASE_URL is not a PostgreSQL address",
        )
    })?;
    connect(options).await
}

async fn connect(options: PgConnectOptions) -> Result<Db> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await?;
    let bypasses: bool = sqlx::query_scalar(
        "SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&pool)
    .await?;
    if bypasses {
        return Err(refusal(
            Kind::Precondition,
            "the database user is a superuser or has BYPASSRLS, so nothing would keep tenants apart; \
             use one without (docker/initdb/01-databases.sql shows how to make it)",
        ));
    }
    Ok(Db(pool))
}

/// Going back one version needs no restore (docu/deployment.md), so this one
/// must start on tables that the next one has changed already.
static MIGRATIONS: LazyLock<Migrator> = LazyLock::new(|| {
    let mut all = sqlx::migrate!();
    all.set_ignore_missing(true);
    all
});

/// The last migration that this program knows.
pub fn newest() -> i64 {
    MIGRATIONS.iter().map(|m| m.version).max().unwrap_or(0)
}

/// The oldest program that still runs on the tables of this one: the last
/// migration it knows. Two instances are updated one after the other, so it is
/// at least the one of the release before (FR-1309); a migration that breaks
/// that one says so here. Since 0018 there are keys that sign events; a program
/// from before would take them for its own.
pub const OLDEST_THAT_RUNS: i64 = 21;

impl Db {
    /// The last migration that was applied; `None` for a new database.
    pub async fn version(&self) -> Result<Option<i64>> {
        let there = "SELECT to_regclass('_sqlx_migrations') IS NOT NULL";
        if !sqlx::query_scalar::<_, bool>(there)
            .fetch_one(&self.0)
            .await?
        {
            return Ok(None);
        }
        let last = "SELECT max(version) FROM _sqlx_migrations";
        Ok(sqlx::query_scalar(last).fetch_one(&self.0).await?)
    }

    /// Whether this is a database of an older idp.
    pub async fn is_behind(&self) -> Result<bool> {
        let newest = MIGRATIONS.iter().map(|m| m.version).max();
        Ok(self.version().await?.is_some_and(|v| Some(v) < newest))
    }

    pub async fn migrate(&self) -> Result<()> {
        let newest = MIGRATIONS.iter().map(|m| m.version).max();
        if self.version().await? > newest {
            tracing::warn!(
                "a newer idp changed this database; this works for one version, not for more"
            );
        }
        Ok(MIGRATIONS.run(&self.0).await?)
    }

    /// Brings a new database to where another one was.
    pub async fn migrate_to(&self, version: i64) -> Result<()> {
        if !MIGRATIONS.version_exists(version) {
            return Err(refusal(
                Kind::Precondition,
                "this was made by a newer idp; restore it with that one",
            ));
        }
        Ok(MIGRATIONS.run_to(version, &self.0).await?)
    }

    /// Begins to read everything as it is now, whatever others write.
    pub async fn snapshot(&self) -> Result<Transaction<'static, Postgres>> {
        let begin = "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";
        Ok(self.0.begin_with(begin).await?)
    }

    /// Begins a transaction of one tenant.
    pub async fn tenant(&self, t: TenantId) -> Result<Tx> {
        let mut tx = self.0.begin().await?;
        // Until the end of the transaction; the next one sets its own.
        sqlx::query("SELECT set_config('idp.tenant', $1, true)")
            .bind(t.0.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(Tx(tx, t))
    }

    /// For the tables that belong to no tenant: tenants, tenant_hosts and
    /// installation. On all others a query fails here.
    pub fn no_tenant(&self) -> &PgPool {
        &self.0
    }

    /// Checks that the sealing key fits this database; the first start puts
    /// down the proof.
    pub async fn check_key(&self, keys: &Keys) -> Result<()> {
        sqlx::query("INSERT INTO installation (proof) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(keys.seal(PROOF, b"idp")?)
            .execute(&self.0)
            .await?;
        // For the other instance, which may have an older program (FR-1309).
        if self.version().await? == Some(newest()) {
            sqlx::query("UPDATE installation SET runs_from = $1 WHERE runs_from <> $1")
                .bind(OLDEST_THAT_RUNS)
                .execute(&self.0)
                .await?;
        }
        self.opens(keys).await
    }

    /// The same without writing anything, so also at a copy.
    pub async fn opens(&self, keys: &Keys) -> Result<()> {
        let proof: Vec<u8> = sqlx::query_scalar("SELECT proof FROM installation")
            .fetch_one(&self.0)
            .await?;
        keys.open(PROOF, &proof).map(drop).map_err(|_| {
            refusal(
                Kind::Precondition,
                "the key in IDP_SEALING_KEY_FILE is not the one this database was sealed with",
            )
        })
    }

    /// Hears what the database says on a channel (NOTIFY).
    pub async fn listen(&self, channel: &str) -> Result<Ear> {
        let mut ear = PgListener::connect_with(&self.0).await?;
        ear.listen(channel).await?;
        Ok(Ear(ear))
    }

    pub async fn close(&self) {
        self.0.close().await;
    }
}

/// Hears one channel, over a connection of its own.
pub struct Ear(PgListener);

impl Ear {
    /// Waits for the next message.
    pub async fn next(&mut self) -> Result<String> {
        Ok(self.0.recv().await?.payload().to_owned())
    }
}

impl Tx {
    /// Where queries run.
    pub fn on(&mut self) -> &mut PgConnection {
        &mut self.0
    }

    pub fn tenant(&self) -> TenantId {
        self.1
    }

    /// Writes an entry of the audit log. If it says for which state of rights
    /// the change was decided, that must still be the state, and it stays so
    /// until the end of the transaction (FR-306).
    pub async fn note(&mut self, n: &Note) -> Result<()> {
        if let Some(seen) = n.origin.seen {
            let state = "SELECT rights_state FROM tenants WHERE id = $1 FOR NO KEY UPDATE";
            let state: i64 = sqlx::query_scalar(state)
                .bind(self.1.0)
                .fetch_one(self.on())
                .await?;
            if state != seen {
                return Err(refusal(
                    Kind::Conflict,
                    "rights were changed in the meantime; look at it again",
                ));
            }
        }
        self.audit_lock("SELECT pg_advisory_xact_lock_shared(hashtextextended('audit ' || $1, 0))")
            .await?;
        let (kind, actor) = match n.origin.by {
            By::Person(id) => ("person", Some(id)),
            By::Command => ("command", None),
            By::Stranger => ("stranger", None),
            By::Clockwork => ("clockwork", None),
        };
        sqlx::query(
            "INSERT INTO audit (tenant_id, at, actor_kind, actor, address, action, object, before, after) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(self.1.0)
        .bind(n.at)
        .bind(kind)
        .bind(actor)
        .bind(&n.origin.address)
        .bind(n.action)
        .bind(&n.object)
        .bind(&n.before)
        .bind(&n.after)
        .execute(self.on())
        .await?;
        Ok(())
    }

    /// Waits until every transaction that is writing entries has ended, and
    /// lets no new one begin. After it, no entry can appear any more with a
    /// number below one that is visible.
    pub async fn hold_audit(&mut self) -> Result<()> {
        self.audit_lock("SELECT pg_advisory_xact_lock(hashtextextended('audit ' || $1, 0))")
            .await
    }

    /// `sql` takes the tenant and locks its log, for writing or for sealing.
    async fn audit_lock(&mut self, sql: &'static str) -> Result<()> {
        let tenant = self.1.0.to_string();
        sqlx::query(sql).bind(tenant).execute(self.on()).await?;
        Ok(())
    }

    pub async fn commit(self) -> Result<()> {
        Ok(self.0.commit().await?)
    }
}

#[cfg(test)]
pub mod testdb {
    //! Gives each test its own PostgreSQL schema with the migrations applied.

    use idp_core::kernel::Time;
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    use super::*;

    /// The test database of compose.yml.
    const DEFAULT_URL: &str = "postgres://idp:idp@127.0.0.1:5440/idp_test?sslmode=disable";

    /// Runs `test` on a fresh schema and drops it afterwards. Without a
    /// database the test is skipped, unless IDP_TEST_REQUIRE_DB=1 (CI).
    pub async fn with<F: Future<Output = ()>>(test: impl FnOnce(Db) -> F) {
        empty(async |db| {
            db.migrate().await.unwrap_or_else(|e| panic!("{e}"));
            test(db).await;
        })
        .await;
    }

    /// The same without any table.
    pub async fn empty(test: impl AsyncFnOnce(Db)) {
        let url = std::env::var("IDP_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_owned());
        let mut admin = match PgConnection::connect(&url).await {
            Ok(c) => c,
            Err(e) if std::env::var("IDP_TEST_REQUIRE_DB").as_deref() == Ok("1") => {
                panic!("test database: {e}")
            }
            Err(e) => {
                eprintln!(
                    "skipped, no test database ({e}); start it with `docker compose up -d db`"
                );
                return;
            }
        };
        let schema = format!("t_{}", Uuid::now_v7().simple());
        let sql = format!("CREATE SCHEMA {schema}");
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();

        let options: PgConnectOptions = url.parse().unwrap();
        let db = connect(options.options([("search_path", schema.as_str())]))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        test(db.clone()).await;
        db.close().await;

        let sql = format!("DROP SCHEMA {schema} CASCADE");
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    /// A tenant with the host `name`.
    pub async fn tenant(db: &Db, name: &str) -> TenantId {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO tenants (id, name, created_at) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(name)
            .bind(Time::UNIX_EPOCH)
            .execute(db.no_tenant())
            .await
            .unwrap();
        sqlx::query("INSERT INTO tenant_hosts (host, tenant_id, internal) VALUES ($1, $2, false)")
            .bind(name)
            .bind(id)
            .execute(db.no_tenant())
            .await
            .unwrap();
        TenantId(id)
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::{Origin, Time};

    use super::*;

    /// Tables that belong to no tenant.
    const SHARED: &[&str] = &[
        "_sqlx_migrations",
        "installation",
        "tenants",
        "tenant_hosts",
    ];

    /// The way back after an update (docu/deployment.md).
    #[tokio::test]
    async fn starts_on_a_database_of_the_next_version() {
        testdb::with(async |db| {
            let next = "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
                        VALUES (9999, 'the next one', true, '', 0)";
            sqlx::query(next).execute(db.no_tenant()).await.unwrap();
            assert!(!db.is_behind().await.unwrap());
            db.migrate().await.unwrap();
        })
        .await;
    }

    /// FR-002, T24: a new table cannot forget it.
    #[tokio::test]
    async fn every_table_belongs_to_a_tenant() {
        testdb::with(async |db| {
            let tables: Vec<(String, bool, bool, i64)> = sqlx::query_as(
                "SELECT c.relname::text, c.relrowsecurity, c.relforcerowsecurity, \
                        (SELECT count(*) FROM pg_policy p WHERE p.polrelid = c.oid) \
                 FROM pg_class c WHERE c.relkind = 'r' AND c.relnamespace = current_schema()::regnamespace",
            )
            .fetch_all(db.no_tenant())
            .await
            .unwrap();
            let mut seen = 0;
            for (table, enabled, forced, policies) in &tables {
                if SHARED.contains(&table.as_str()) {
                    continue;
                }
                seen += 1;
                assert!(*enabled && *forced, "{table}: row level security is not forced");
                assert_eq!(*policies, 1, "{table}: one policy");
            }
            assert!(seen >= 8, "the test looks in the wrong place");

            // The first column of the primary key and of every foreign key.
            let keys: Vec<(String, String, String)> = sqlx::query_as(
                "SELECT c.relname::text, k.conname::text, a.attname::text \
                 FROM pg_constraint k JOIN pg_class c ON c.oid = k.conrelid \
                 JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.conkey[1] \
                 WHERE k.contype IN ('p', 'f') AND c.relnamespace = current_schema()::regnamespace",
            )
            .fetch_all(db.no_tenant())
            .await
            .unwrap();
            for (table, key, first) in keys {
                if !SHARED.contains(&table.as_str()) {
                    assert_eq!(first, "tenant_id", "{table}: {key} begins with another column");
                }
            }
        })
        .await;
    }

    #[tokio::test]
    async fn without_a_tenant_a_query_fails() {
        testdb::with(async |db| {
            let (a, b) = (testdb::tenant(&db, "a").await, testdb::tenant(&db, "b").await);
            let count = "SELECT count(*) FROM audit";
            let mut tx = db.tenant(a).await.unwrap();
            let id = Uuid::nil();
            let note = Origin::command().note(Time::UNIX_EPOCH, "test", "x", id);
            tx.note(&note).await.unwrap();
            tx.commit().await.unwrap();
            for (tenant, there) in [(a, 1), (b, 0)] {
                let mut tx = db.tenant(tenant).await.unwrap();
                let n: i64 = sqlx::query_scalar(count).fetch_one(tx.on()).await.unwrap();
                assert_eq!(n, there);
            }
            // Many times, because a pooled connection may remember something.
            for _ in 0..20 {
                let n = sqlx::query_scalar::<_, i64>(count)
                    .fetch_one(db.no_tenant())
                    .await;
                assert!(n.is_err(), "found {n:?}");
            }
            // A row cannot be put into another tenant either.
            let mut tx = db.tenant(a).await.unwrap();
            let smuggled = sqlx::query(
                "INSERT INTO failures (tenant_id, id, who, network, at) VALUES ($1, $1, '', '', now())",
            )
            .bind(b.0)
            .execute(tx.on())
            .await;
            assert!(smuggled.is_err());
        })
        .await;
    }

    #[tokio::test]
    async fn the_log_is_insert_only() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let mut tx = db.tenant(t).await.unwrap();
            let note = Origin::command().note(Time::UNIX_EPOCH, "test", "x", Uuid::nil());
            tx.note(&note).await.unwrap();
            tx.commit().await.unwrap();
            for sql in [
                "UPDATE audit SET action = 'nothing'",
                "DELETE FROM audit",
                "TRUNCATE audit",
                "DELETE FROM audit_seals",
            ] {
                let mut tx = db.tenant(t).await.unwrap();
                let e = sqlx::query(sql).execute(tx.on()).await.unwrap_err();
                assert!(e.to_string().contains("insert only"), "{sql}: {e}");
            }
        })
        .await;
    }

    #[tokio::test]
    async fn another_key_is_noticed_at_the_start() {
        testdb::with(async |db| {
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            db.check_key(&keys).await.unwrap();
            db.check_key(&keys).await.unwrap();
            let other = Keys::parse(&Keys::new_line()).unwrap();
            assert!(db.check_key(&other).await.is_err());
        })
        .await;
    }
}
