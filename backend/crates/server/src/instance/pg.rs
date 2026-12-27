//! This instance's own database: how it stands, and what the rules want done
//! to it. PostgreSQL does the copying.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use idp_core::instance::{Alone, Base, Copy, Number, Standing, other};
use idp_core::kernel::{Kind, Result, Time, refusal};
use sha2::{Digest, Sha256};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

use crate::db::Db;

/// Whoever does not answer for so long does not answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// The copy says every second how far it is (`wal_receiver_status_interval`).
const REPLY: Duration = Duration::from_secs(5);
/// Raising ends before that, or not at all.
const RAISING: Duration = Duration::from_secs(60);
/// So long a checkpoint may take; else it is asked for again.
const CHECKPOINT: Duration = Duration::from_secs(20);
const BEAT: Duration = Duration::from_secs(2);

/// The name under which instance `n` copies.
pub fn name(n: Number) -> String {
    format!("idp_{n}")
}

/// A value, and since when it is the same.
#[derive(Clone, Copy)]
struct Since<T>(T, Instant);

impl<T: PartialEq> Since<T> {
    fn now(&mut self, value: T) -> Duration {
        if self.0 != value {
            *self = Since(value, Instant::now());
        }
        self.1.elapsed()
    }
}

struct Seen {
    /// How far my own disk was at the last look.
    flushed: i64,
    /// What the copy said last. Its clock is not mine, so only whether it changes.
    reply: Since<Option<Time>>,
    /// The last change that came here.
    came: Since<Option<Time>>,
}

/// What one look finds.
#[derive(Clone, Debug)]
pub struct Look {
    pub base: Base,
    /// Which installation it is: the same in both databases, and in no other.
    pub which: Option<String>,
    /// The last migration, and the oldest program that runs on these tables.
    pub version: Option<i64>,
    pub runs_from: i64,
    /// How far the database is in what the writer has written.
    pub reached: Option<i64>,
    /// Since when no change has come to a copy.
    pub quiet: Duration,
}

pub struct Database {
    options: PgConnectOptions,
    me: Number,
    line: tokio::sync::Mutex<Option<PgConnection>>,
    seen: Mutex<Seen>,
    confirmed: Mutex<Instant>,
    writes: AtomicBool,
}

impl Database {
    pub fn new(url: &str, me: Number) -> Result<Arc<Database>> {
        let options: PgConnectOptions = url.parse().map_err(|_| {
            let text = "IDP_DATABASE_URL is not a PostgreSQL address";
            refusal(Kind::Invalid, text)
        })?;
        let now = Instant::now();
        Ok(Arc::new(Database {
            options: options.application_name("idp instance"),
            me,
            line: tokio::sync::Mutex::default(),
            seen: Mutex::new(Seen {
                flushed: i64::MAX,
                reply: Since(None, now),
                came: Since(None, now),
            }),
            confirmed: Mutex::new(now),
            writes: AtomicBool::new(false),
        }))
    }

    /// How long ago a change of this instance was confirmed.
    pub fn unconfirmed(&self) -> Duration {
        self.confirmed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed()
    }

    /// Runs `what` on the one connection for this. If it takes too long or
    /// fails, the next one gets a new connection.
    async fn on<T>(
        &self,
        patience: Duration,
        what: impl AsyncFnOnce(&mut PgConnection) -> Result<T>,
    ) -> Result<T> {
        let mut line = self.line.lock().await;
        let mut conn = match line.take() {
            Some(conn) => conn,
            None => {
                let new = PgConnection::connect_with(&self.options);
                tokio::time::timeout(PATIENCE, new).await??
            }
        };
        let done = tokio::time::timeout(patience, what(&mut conn)).await??;
        *line = Some(conn);
        Ok(done)
    }

    pub async fn look(&self) -> Look {
        let found = self.on(PATIENCE, async |c| self.find(c).await).await;
        let look = found.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "the database does not answer");
            Look {
                base: Base::Missing,
                which: None,
                version: None,
                runs_from: 0,
                reached: None,
                quiet: Duration::ZERO,
            }
        });
        let writes = matches!(look.base, Base::Writes { .. });
        self.writes.store(writes, Ordering::Relaxed);
        look
    }

    async fn find(&self, c: &mut PgConnection) -> Result<Look> {
        let row = sqlx::query(
            "SELECT pg_is_in_recovery() AS copies, \
                    to_regclass('installation') IS NOT NULL AND to_regclass('_sqlx_migrations') IS NOT NULL AS there, \
                    current_setting('synchronous_standby_names') <> '' AS waits, \
                    pg_wal_lsn_diff(CASE WHEN pg_is_in_recovery() \
                                         THEN greatest(pg_last_wal_receive_lsn(), pg_last_wal_replay_lsn()) \
                                         ELSE pg_current_wal_flush_lsn() END, '0/0')::bigint AS reached, \
                    EXISTS (SELECT FROM pg_stat_wal_receiver WHERE status = 'streaming') AS streams, \
                    pg_last_xact_replay_timestamp() AS last",
        )
        .fetch_one(&mut *c)
        .await?;
        let copies: bool = row.try_get("copies")?;
        let last: Option<Time> = row.try_get("last")?;
        let quiet = self.seen().came.now(last);
        let reached: Option<i64> = row.try_get("reached")?;
        if !row.try_get::<bool, _>("there")? {
            return Ok(Look {
                base: Base::Empty,
                which: None,
                version: None,
                runs_from: 0,
                reached,
                quiet,
            });
        }
        // An older idp made this table without these columns.
        let own = sqlx::query(
            "SELECT coalesce((j ->> 'term')::bigint, 0) AS term, coalesce((j ->> 'writer')::int, 1) AS writer, \
                    (j ->> 'alone_since')::timestamptz AS since, \
                    coalesce((j ->> 'alone_by_person')::boolean, false) AS person, j ->> 'proof' AS proof, \
                    coalesce((j ->> 'runs_from')::bigint, 0) AS runs_from \
             FROM (SELECT to_jsonb(i) AS j FROM installation i) x",
        )
        .fetch_optional(&mut *c)
        .await?;
        let version: Option<i64> = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&mut *c)
            .await?;
        let (mut standing, mut which, mut runs_from) = (Standing::ONE, None, 0);
        if let Some(own) = own {
            let since: Option<Time> = own.try_get("since")?;
            let by_person = own.try_get("person")?;
            standing = Standing {
                term: own.try_get("term")?,
                writer: Number::try_from(own.try_get::<i32, _>("writer")?)?,
                alone: since.map(|since| Alone { since, by_person }),
            };
            let digest = Sha256::digest(own.try_get::<String, _>("proof")?);
            runs_from = own.try_get("runs_from")?;
            which = Some(digest.iter().map(|b| format!("{b:02x}")).collect());
        }
        let base = if copies {
            Base::Copies {
                standing,
                streams: row.try_get("streams")?,
                last,
            }
        } else {
            let copy = self.copy(c, reached.unwrap_or(0)).await?;
            Base::Writes {
                standing,
                waits: row.try_get("waits")?,
                copy,
            }
        };
        Ok(Look {
            base,
            which,
            version,
            runs_from,
            reached,
            quiet,
        })
    }

    async fn copy(&self, c: &mut PgConnection, flushed: i64) -> Result<Copy> {
        let row: Option<(Option<i64>, Option<Time>)> = sqlx::query_as(
            "SELECT pg_wal_lsn_diff(flush_lsn, '0/0')::bigint, reply_time FROM pg_stat_replication \
             WHERE application_name = $1 AND state = 'streaming'",
        )
        .bind(name(other(self.me)))
        .fetch_optional(c)
        .await?;
        let waits_long = self.unconfirmed() >= REPLY;
        let mut seen = self.seen();
        let before = std::mem::replace(&mut seen.flushed, flushed);
        let Some((has, reply)) = row else {
            return Ok(Copy::Missing);
        };
        if seen.reply.now(reply) >= REPLY {
            return Ok(Copy::Missing);
        }
        Ok(match has {
            // All that was on my disk a moment ago. If my own disk hangs, this
            // stays so, and then it is not the copy that is missing.
            Some(has) if has >= before => Copy::There,
            _ if waits_long => Copy::Missing,
            _ => Copy::Behind,
        })
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes a change that means nothing, again and again, on a connection of
    /// its own: it hangs for as long as nothing can be confirmed.
    pub async fn beat(self: Arc<Self>) {
        loop {
            if self.writes.load(Ordering::Relaxed)
                && let Err(e) = self.beat_on().await
            {
                tracing::warn!(error = %e, "a change could not be saved");
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    async fn beat_on(&self) -> Result<()> {
        let mut c = PgConnection::connect_with(&self.options).await?;
        while self.writes.load(Ordering::Relaxed) {
            let began = Instant::now();
            sqlx::query("SELECT pg_logical_emit_message(true, 'idp', 'alive')")
                .execute(&mut c)
                .await?;
            *self.confirmed.lock().unwrap_or_else(|e| e.into_inner()) = began;
            tokio::time::sleep(BEAT).await;
        }
        Ok(())
    }

    /// Whether a change waits until the copy has it, from now on.
    pub async fn wait_for_copy(&self, yes: bool) -> Result<()> {
        let names = if yes {
            name(other(self.me))
        } else {
            String::new()
        };
        self.on(PATIENCE * 2, async |c| set_names(c, &names).await)
            .await
    }

    /// Returns when PostgreSQL surely waits for the copy. A connection sees the
    /// setting before that: whether changes wait is said by the process that also
    /// writes checkpoints, and it reads the settings only when it begins one.
    pub async fn surely_waits(&self) -> Result<()> {
        self.on(CHECKPOINT, async |c| {
            sqlx::raw_sql("CHECKPOINT").execute(c).await?;
            Ok(())
        })
        .await
    }

    /// Writes down who writes. If it is not said to have worked, it may still
    /// have.
    pub async fn stand(&self, s: &Standing, by: &str, patience: Duration) -> Result<()> {
        self.on(patience, async |c| {
            // After a cut in the history programs compare everything (T23).
            let cut = by == "take_over";
            let alone = s.alone.as_ref();
            sqlx::query(
                "UPDATE installation SET term = $1, writer = $2, alone_since = $3, alone_by_person = $4, \
                        term_by = CASE WHEN term = $1 THEN term_by ELSE $5 END, \
                        epoch = CASE WHEN $6 THEN greatest(epoch + 1, extract(epoch FROM now())::bigint) \
                                     ELSE epoch END",
            )
            .bind(s.term)
            .bind(i16::from(s.writer))
            .bind(alone.map(|a| a.since))
            .bind(alone.is_some_and(|a| a.by_person))
            .bind(by)
            .bind(cut)
            .execute(c)
            .await?;
            Ok(())
        })
        .await
    }

    /// The copy becomes a database that takes changes.
    pub async fn raise(&self) -> Result<()> {
        self.on(RAISING + PATIENCE, async |c| {
            // The name came along with the copy. Nobody would be there to wait for.
            set_names(c, "").await?;
            let raised: bool = sqlx::query_scalar("SELECT pg_promote(true, $1)")
                .bind(i32::try_from(RAISING.as_secs())?)
                .fetch_one(c)
                .await?;
            raised.then_some(()).ok_or_else(|| {
                let text = "PostgreSQL did not make the copy a writer in a minute; see its log";
                refusal(Kind::Precondition, text)
            })
        })
        .await
    }
}

async fn set_names(c: &mut PgConnection, names: &str) -> Result<()> {
    // It takes no parameter. The names are our own.
    let set = format!("ALTER SYSTEM SET synchronous_standby_names TO '{names}'");
    sqlx::raw_sql(AssertSqlSafe(set)).execute(&mut *c).await?;
    sqlx::query("SELECT pg_reload_conf()")
        .execute(&mut *c)
        .await?;
    loop {
        let now: String = sqlx::query_scalar("SELECT current_setting('synchronous_standby_names')")
            .fetch_one(&mut *c)
            .await?;
        if now == names {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// How the database stands for somebody who only wants to use it: the number,
/// who writes, and whether it follows another one.
pub async fn standing(db: &Db) -> Result<(i64, Number, bool)> {
    if db.version().await?.is_none() {
        return Ok((0, 1, false));
    }
    let row: Option<(i64, i32, bool)> = sqlx::query_as(
        "SELECT coalesce((to_jsonb(i) ->> 'term')::bigint, 0), coalesce((to_jsonb(i) ->> 'writer')::int, 1), \
                pg_is_in_recovery() FROM installation i",
    )
    .fetch_optional(db.no_tenant())
    .await?;
    let (term, writer, copies) = row.unwrap_or((0, 1, false));
    Ok((term, writer.try_into()?, copies))
}

/// What nobody was told of yet: how it is now, and how it came to it.
pub struct Untold {
    pub term: i64,
    pub writer: Number,
    pub by: String,
    pub alone: Option<Alone>,
    /// The writer is another one, or it is the first time.
    pub changed: bool,
    now: String,
}

pub async fn untold(db: &Db) -> Result<Option<Untold>> {
    let row = sqlx::query(
        "SELECT term, writer, term_by, term_told, alone_since, alone_by_person FROM installation",
    )
    .fetch_optional(db.no_tenant())
    .await?;
    let Some(row) = row else { return Ok(None) };
    let (term, told): (i64, String) = (row.try_get("term")?, row.try_get("term_told")?);
    let since: Option<Time> = row.try_get("alone_since")?;
    let by_person = row.try_get("alone_by_person")?;
    let alone = since.map(|since| Alone { since, by_person });
    let now = match &alone {
        Some(_) => format!("{term} alone"),
        None => term.to_string(),
    };
    Ok((now != told).then_some(Untold {
        term,
        writer: row.try_get::<i16, _>("writer")?.try_into()?,
        by: row.try_get("term_by")?,
        alone,
        changed: told.split(' ').next() != Some(&term.to_string()),
        now,
    }))
}

pub async fn told(db: &Db, what: &Untold) -> Result<()> {
    sqlx::query("UPDATE installation SET term_told = $1")
        .bind(&what.now)
        .execute(db.no_tenant())
        .await?;
    Ok(())
}
