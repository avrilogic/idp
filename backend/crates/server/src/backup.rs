//! Writes the backups: every night all that a restore needs, and every minute
//! the new entries of the audit log, the journal (docu/operations.md, "Backup
//! and restore"). Both are encrypted to a key whose private half is on no
//! server. Other machines fetch the files.
//!
//! Read with idp's own user, tenant by tenant, in one snapshot: no user that
//! bypasses row level security is needed for it.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use age::pq::{Identity, Recipient};
use age::secrecy::ExposeSecret;
use age::stream::StreamWriter;
use futures_util::TryStreamExt;
use idp_core::kernel::{Duration, Kind, Result, TenantId, Time, Uuid, refusal};
use serde_json::json;
use sqlx::{AssertSqlSafe, PgConnection};
use tokio::sync::Mutex;

use crate::db::Db;

/// What a backup holds. What another table needs comes before it.
pub const KEPT: &[&str] = &[
    "installation",
    "tenants",
    "tenant_hosts",
    "accounts",
    "gone_accounts",
    "addresses",
    "photos",
    "usernames",
    "passkeys",
    "known_browsers",
    "groups",
    "group_members",
    "clients",
    "client_secrets",
    "client_access",
    "client_groups",
    "client_accounts",
    "outposts",
    "outpost_hosts",
    "agents",
    "agent_limits",
    "catalogues",
    "own_roles",
    "grants",
    "program_grants",
    "networks",
    "rules",
    "upstreams",
    "upstream_links",
    "notification_ways",
    "program_addresses",
    "audit",
    "audit_seals",
];

/// Of these, the ones that belong to no tenant.
const SHARED: &[&str] = &["installation", "tenants", "tenant_hosts"];

/// The end of a table, as COPY writes it; no row looks like it.
pub const END: &str = "\\.";

/// The version of the format, not of the database.
pub const FORMAT: u64 = 1;

const DAILY: usize = 30;
const MONTHLY: usize = 12;
/// Reaches back to the oldest daily backup.
const JOURNAL: Duration = Duration::days(35);
/// The hour of the night, in UTC.
const HOUR: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Backup,
    Journal,
}

impl What {
    pub fn word(self) -> &'static str {
        match self {
            What::Backup => "backup",
            What::Journal => "journal",
        }
    }
}

/// E.g. `backup-2026-12-24T02-00-07Z.age`: sorted by name is sorted by time.
pub fn name(what: What, at: Time) -> String {
    let (d, (h, m, s)) = (at.date(), at.time().as_hms());
    let (y, month) = (d.year(), u8::from(d.month()));
    format!(
        "{}-{y:04}-{month:02}-{:02}T{h:02}-{m:02}-{s:02}Z.age",
        what.word(),
        d.day()
    )
}

/// When a file of this kind was made; `None` for every other file.
pub fn made_at(what: What, name: &str) -> Option<Time> {
    let rest = name.strip_prefix(what.word())?.strip_prefix('-')?;
    let numbers: Vec<u16> = rest
        .strip_suffix("Z.age")?
        .split(['-', 'T'])
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let [y, month, d, h, m, s] = numbers[..] else {
        return None;
    };
    let small = |n: u16| u8::try_from(n).ok();
    let date = time::Date::from_calendar_date(
        i32::from(y),
        time::Month::try_from(small(month)?).ok()?,
        small(d)?,
    );
    let time = time::Time::from_hms(small(h)?, small(m)?, small(s)?);
    Some(date.ok()?.with_time(time.ok()?).assume_utc())
}

/// The last time it was night.
fn last_night(now: Time) -> Time {
    let today = now.date().with_time(time::Time::MIDNIGHT).assume_utc();
    let night = today + Duration::hours(i64::from(HOUR));
    if night > now {
        night - Duration::DAY
    } else {
        night
    }
}

/// The backups to throw away, of all there are: kept are the newest and the
/// first of each month.
fn too_old(mut backups: Vec<(Time, String)>) -> Vec<String> {
    backups.sort();
    let mut months: BTreeMap<(i32, u8), Time> = BTreeMap::new();
    for (at, _) in &backups {
        let month = (at.year(), u8::from(at.month()));
        months.entry(month).or_insert(*at);
    }
    let firsts: Vec<Time> = months.into_values().rev().take(MONTHLY).collect();
    let newest = backups.len().saturating_sub(DAILY);
    backups
        .into_iter()
        .take(newest)
        .filter(|(at, _)| !firsts.contains(at))
        .map(|(_, name)| name)
        .collect()
}

/// A new pair of keys: the private half for the password safe, the public one
/// for `IDP_BACKUP_KEY`.
pub fn new_key() -> (String, String) {
    let key = Identity::generate();
    let private = key.to_string().expose_secret().to_owned();
    (private, key.to_public().to_string())
}

pub struct Backups {
    db: Db,
    dir: PathBuf,
    to: Recipient,
    /// One file at a time.
    turn: Mutex<()>,
}

/// A file that is being written. It gets its name when it is complete.
struct Out {
    age: StreamWriter<BufWriter<File>>,
    rows: BTreeMap<&'static str, u64>,
}

impl Out {
    fn line(&mut self, v: &serde_json::Value) -> Result<()> {
        Ok(writeln!(self.age, "{v}")?)
    }

    /// Writes the rows that `which` finds, once for each tenant.
    async fn table(
        &mut self,
        db: &mut PgConnection,
        table: &'static str,
        which: &[(Option<TenantId>, String)],
    ) -> Result<()> {
        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT column_name::text FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name = $1 ORDER BY ordinal_position",
        )
        .bind(table)
        .fetch_all(&mut *db)
        .await?;
        if columns.is_empty() {
            return Ok(()); // An older database has no such table yet.
        }
        self.line(&json!({ "table": table, "columns": columns }))?;
        let (mut written, mut there) = (0, 0);
        for (t, which) in which {
            if let Some(t) = t {
                enter(db, *t).await?;
            }
            let sql = format!("SELECT count(*) FROM {table} WHERE {which}");
            there += sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql))
                .fetch_one(&mut *db)
                .await?;
            let columns = columns.join(", ");
            let sql = format!("COPY (SELECT {columns} FROM {table} WHERE {which}) TO STDOUT");
            let mut rows = db.copy_out_raw(&sql).await?;
            while let Some(chunk) = rows.try_next().await? {
                // A line break inside of a value is written as \n.
                written += chunk.iter().filter(|b| **b == b'\n').count();
                self.age.write_all(&chunk)?;
            }
        }
        writeln!(self.age, "{END}")?;
        if i64::try_from(written)? != there {
            return Err(refusal(
                Kind::Precondition,
                format!("the backup has {written} rows of {table}, the database {there}"),
            ));
        }
        self.rows.insert(table, written.try_into()?);
        Ok(())
    }
}

async fn enter(db: &mut PgConnection, t: TenantId) -> Result<()> {
    sqlx::query("SELECT set_config('idp.tenant', $1, true)")
        .bind(t.0.to_string())
        .execute(db)
        .await?;
    Ok(())
}

/// Rounded up. What only root may write to counts as neither.
#[cfg_attr(not(unix), allow(dead_code))]
fn percent(used: u64, free: u64) -> Option<u8> {
    let (used, all) = (u128::from(used), u128::from(used) + u128::from(free));
    u8::try_from((used * 100).div_ceil((all > 0).then_some(all)?)).ok()
}

impl Backups {
    pub fn new(db: Db, dir: &str, to: &str) -> Result<Backups> {
        let to = to.parse().map_err(|e| {
            let what = "IDP_BACKUP_KEY is not a key that `idp backup new-key` has printed";
            refusal(Kind::Invalid, format!("{what}: {e}"))
        })?;
        fs::create_dir_all(dir)
            .map_err(|e| refusal(Kind::Invalid, format!("IDP_BACKUP_DIR: {e}")))?;
        Ok(Backups {
            db,
            dir: dir.into(),
            to,
            turn: Mutex::default(),
        })
    }

    /// The files of a kind, the oldest first.
    fn files(&self, what: What) -> Result<Vec<(Time, String)>> {
        let mut found = vec![];
        for entry in fs::read_dir(&self.dir)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            found.extend(made_at(what, &name).map(|at| (at, name)));
        }
        found.sort();
        Ok(found)
    }

    /// How full the disk is that they lie on, in per cent as `df` counts them.
    /// None where that cannot be asked.
    pub fn full(&self) -> Option<u8> {
        #[cfg(unix)]
        {
            let s = rustix::fs::statvfs(&self.dir).ok()?;
            percent(s.f_blocks.checked_sub(s.f_bfree)?, s.f_bavail)
        }
        #[cfg(not(unix))]
        None
    }

    /// When the last one was made.
    pub fn last(&self, what: What) -> Result<Option<Time>> {
        Ok(self.files(what)?.last().map(|(at, _)| *at))
    }

    pub fn count(&self, what: What) -> Result<usize> {
        Ok(self.files(what)?.len())
    }

    /// Writes the journal, and a backup if there is none of the last night.
    pub async fn every_minute(&self, now: Time) -> Result<()> {
        self.journal(now).await?;
        let last = self.last(What::Backup)?;
        if last.is_none_or(|at| at < last_night(now)) {
            self.dump(now).await?;
        }
        Ok(())
    }

    /// `now`, or the next second that no backup is named after, when it has
    /// come: a new version writes one before it changes the tables and one as
    /// the new writer, often in the same second. To be asked before the
    /// snapshot, since a restore reads the journal from this time on.
    async fn free_second(&self, mut now: Time) -> Time {
        while self.dir.join(name(What::Backup, now)).exists() {
            let next = now.truncate_to_second() + Duration::SECOND;
            tokio::time::sleep((next - now).unsigned_abs()).await;
            now = next;
        }
        now
    }

    /// Writes a backup and throws away what is too old. Returns the file and
    /// how many rows it has.
    pub async fn dump(&self, now: Time) -> Result<(String, u64)> {
        let _turn = self.turn.lock().await;
        let now = self.free_second(now).await;
        let mut tx = self.db.snapshot().await?;
        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants ORDER BY id")
            .fetch_all(&mut *tx)
            .await?;
        let each: Vec<_> = ids
            .iter()
            .map(|t| (Some(TenantId(*t)), format!("tenant_id = '{t}'")))
            .collect();
        let once = [(None, "true".to_owned())];
        let (name, rows) = self
            .write(&mut tx, What::Backup, now, async |out, tx| {
                for table in KEPT {
                    let shared = SHARED.contains(table);
                    out.table(tx, table, if shared { &once } else { &each })
                        .await?;
                }
                Ok(())
            })
            .await?;
        let mut old = too_old(self.files(What::Backup)?);
        let journal = self.files(What::Journal)?.into_iter();
        old.extend(journal.filter(|(at, _)| *at < now - JOURNAL).map(|j| j.1));
        for name in old {
            fs::remove_file(self.dir.join(name))?;
        }
        tracing::info!(file = name, rows, "wrote a backup");
        Ok((name, rows))
    }

    /// Writes what was sealed since the last time. An entry may be in two
    /// files, never in none.
    pub async fn journal(&self, now: Time) -> Result<()> {
        let _turn = self.turn.lock().await;
        let mut tx = self.db.snapshot().await?;
        let all: Vec<(Uuid, i64)> = sqlx::query_as("SELECT id, journaled FROM tenants ORDER BY id")
            .fetch_all(&mut *tx)
            .await?;
        let mut new = vec![];
        for (t, from) in all {
            enter(&mut tx, TenantId(t)).await?;
            let last = "SELECT max(up_to) FROM audit_seals WHERE tenant_id = $1";
            let last: Option<i64> = sqlx::query_scalar(last).bind(t).fetch_one(&mut *tx).await?;
            new.extend(last.filter(|to| *to > from).map(|to| (t, from, to)));
        }
        if new.is_empty() {
            return Ok(());
        }
        let which = |column: &str| -> Vec<(Option<TenantId>, String)> {
            let one = |(t, from, to): &(Uuid, i64, i64)| {
                let which = format!("tenant_id = '{t}' AND {column} > {from} AND {column} <= {to}");
                (Some(TenantId(*t)), which)
            };
            new.iter().map(one).collect()
        };
        self.write(&mut tx, What::Journal, now, async |out, tx| {
            out.table(tx, "audit", &which("number")).await?;
            out.table(tx, "audit_seals", &which("up_to")).await
        })
        .await?;
        tx.commit().await?;
        for (t, _, to) in new {
            sqlx::query("UPDATE tenants SET journaled = $2 WHERE id = $1")
                .bind(t)
                .bind(to)
                .execute(self.db.no_tenant())
                .await?;
        }
        Ok(())
    }

    async fn write(
        &self,
        tx: &mut PgConnection,
        what: What,
        now: Time,
        fill: impl AsyncFnOnce(&mut Out, &mut PgConnection) -> Result<()>,
    ) -> Result<(String, u64)> {
        let name = name(what, now);
        let (path, part) = (self.dir.join(&name), self.dir.join(format!("{name}.part")));
        if path.exists() {
            return Err(refusal(Kind::Exists, format!("there is {name} already")));
        }
        let schema: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&mut *tx)
            .await?;
        // An older database, just before its update, counts no epochs yet.
        let epoch = "SELECT coalesce((to_jsonb(i) ->> 'epoch')::bigint, 1) FROM installation i";
        let epoch: i64 = sqlx::query_scalar(epoch).fetch_one(&mut *tx).await?;

        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o640);
        let file = BufWriter::new(options.open(&part)?);
        let to = std::iter::once(&self.to as &dyn age::Recipient);
        let mut out = Out {
            age: age::Encryptor::with_recipients(to)?.wrap_output(file)?,
            rows: BTreeMap::new(),
        };
        out.line(&json!({
            "idp": what.word(),
            "format": FORMAT,
            "made_at": now.unix_timestamp(),
            "schema": schema,
            "epoch": epoch,
        }))?;
        fill(&mut out, tx).await?;
        let rows = out.rows.values().sum();
        out.line(&json!({ "rows": out.rows }))?;
        let file = out.age.finish()?.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()?;
        fs::rename(part, path)?;
        Ok((name, rows))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::db::testdb;
    use crate::now;
    use crate::seal::Keys;

    /// Drawn from nothing that lasts: whoever has the backup gets no session,
    /// no code and no signing key.
    const LEFT_OUT: &str = "attempts sessions failures signing_keys requests service_sessions codes \
         access_tokens seen_assertions mails mail_turns notifications invitations invitation_groups mail_codes logouts bundles pairings askings \
         program_tokens streams channels events agent_requests agent_codes agent_tokens agent_wishes";

    #[test]
    fn how_full() {
        assert_eq!(percent(84, 16), Some(84));
        assert_eq!(percent(841, 159), Some(85), "rounded up");
        assert_eq!(percent(u64::MAX, 0), Some(100));
        assert_eq!(percent(0, 0), None);
    }

    #[tokio::test]
    async fn no_table_is_forgotten() {
        testdb::with(async |db| {
            let all: Vec<String> = sqlx::query_scalar(
                "SELECT table_name::text FROM information_schema.tables \
                 WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations'",
            )
            .fetch_all(db.no_tenant())
            .await
            .unwrap();
            let known = KEPT.iter().copied().chain(LEFT_OUT.split_whitespace());
            let known: BTreeSet<String> = known.map(str::to_owned).collect();
            assert_eq!(all.into_iter().collect::<BTreeSet<_>>(), known);
        })
        .await;
    }

    #[test]
    fn names_say_when() {
        let at = Time::from_unix_timestamp(1_798_077_607).unwrap();
        let name = name(What::Backup, at);
        assert_eq!(name, "backup-2026-12-24T02-00-07Z.age");
        assert_eq!(made_at(What::Backup, &name), Some(at));
        for other in [
            "journal-2026-12-24T02-00-07Z.age",
            "backup-2026-12-24T02-00-07Z.age.part",
            "backup-2026-13-24T02-00-07Z.age",
            "backup.age",
        ] {
            assert_eq!(made_at(What::Backup, other), None, "{other}");
        }
        assert_eq!(last_night(at), at - Duration::seconds(7));
        let before = at - Duration::seconds(8);
        assert_eq!(
            last_night(before),
            at - Duration::seconds(7) - Duration::DAY
        );
    }

    /// As when a new writer brings the tables up to date: one before, one after.
    #[tokio::test]
    async fn two_of_one_second_are_two_files() {
        testdb::with(async |db| {
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            db.check_key(&keys).await.unwrap();
            let dir = std::env::temp_dir().join(format!("idp-{}", Uuid::now_v7()));
            let backups = Backups::new(db, dir.to_str().unwrap(), &new_key().1).unwrap();
            let at = now();
            let (first, _) = backups.dump(at).await.unwrap();
            let before = fs::read(dir.join(&first)).unwrap();
            let (second, _) = backups.dump(at).await.unwrap();

            assert_eq!(backups.count(What::Backup).unwrap(), 2);
            assert_eq!(fs::read(dir.join(&first)).unwrap(), before, "as it was");
            // A restore reads the journal from this time on: it must not lie
            // after what the backup has.
            let made = made_at(What::Backup, &second).unwrap();
            assert!(at < made && made <= now(), "{at} {made}");
            fs::remove_dir_all(dir).unwrap();
        })
        .await;
    }

    #[test]
    fn a_month_of_days_and_a_year_of_months_stay() {
        let first = Time::from_unix_timestamp(1_767_225_600).unwrap(); // 2026-01-01
        let all = |days: std::ops::Range<i64>| -> Vec<(Time, String)> {
            let one = |d| first + Duration::days(d);
            days.map(|d| (one(d), name(What::Backup, one(d)))).collect()
        };
        assert!(too_old(all(0..30)).is_empty());
        let old = too_old(all(0..500));
        let left: Vec<String> = all(0..500)
            .into_iter()
            .map(|(_, name)| name)
            .filter(|name| !old.contains(name))
            .collect();
        assert_eq!(left.len(), 30 + 11, "one month begins within the 30 days");
        assert_eq!(left[0], "backup-2026-06-01T00-00-00Z.age");
    }
}
