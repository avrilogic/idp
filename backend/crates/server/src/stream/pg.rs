//! Stores streams and their events. Events about sessions are written by the
//! triggers of `0018_streams.sql`, in the transaction that causes them. What has
//! become of accounts is found out here, by comparing with what the program was
//! told last.

use idp_core::kernel::{Note, Origin, Result, TenantId, Time, Uuid, async_trait};
use idp_core::stream::{
    self, Batch, ClearingUp, Event, Known, OpenDeletions, Picture, SHOWN, Session, Shown, State,
    Stream, What,
};
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use std::collections::HashSet;

use crate::db::{Db, Tx};

pub struct Store(pub Db);

/// The first number of a new stream. Numbers only rise, also if the stream
/// before had others: nobody has had an event every millisecond.
fn first(now: Time) -> i64 {
    i64::try_from(now.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX)
}

async fn epoch(tx: &mut Tx) -> Result<i64> {
    let epoch = "SELECT epoch FROM installation";
    Ok(sqlx::query_scalar(epoch).fetch_one(tx.on()).await?)
}

/// Locks the stream: whoever reads or numbers events of it does so alone.
async fn lock(tx: &mut Tx, client: &str, now: Time) -> Result<Option<(Uuid, i64)>> {
    let found = sqlx::query_as(
        "UPDATE streams SET asked_at = greatest(asked_at, $3) WHERE tenant_id = $1 AND client_id = $2 \
         RETURNING id, last",
    );
    let found = found.bind(tx.tenant().0).bind(client).bind(now);
    Ok(found.fetch_optional(tx.on()).await?)
}

/// Numbers what was written since the last time, in the order in which it was.
async fn number(tx: &mut Tx, client: &str, last: i64) -> Result<i64> {
    let new = sqlx::query(
        "WITH new AS (SELECT id, row_number() OVER (ORDER BY id) AS n FROM events \
                      WHERE tenant_id = $1 AND client_id = $2 AND number IS NULL) \
         UPDATE events e SET number = $3 + new.n FROM new \
         WHERE e.tenant_id = $1 AND e.client_id = $2 AND e.id = new.id",
    )
    .bind(tx.tenant().0)
    .bind(client)
    .bind(last)
    .execute(tx.on())
    .await?;
    Ok(last + i64::try_from(new.rows_affected())?)
}

async fn last_is(tx: &mut Tx, client: &str, last: i64) -> Result<()> {
    sqlx::query("UPDATE streams SET last = $3 WHERE tenant_id = $1 AND client_id = $2")
        .bind(tx.tenant().0)
        .bind(client)
        .bind(last)
        .execute(tx.on())
        .await?;
    Ok(())
}

/// An account as the program may see it now, and what it was told.
struct Seen {
    account: Uuid,
    there: bool,
    open: bool,
    claims: Value,
    told_open: bool,
    /// Whether it was told these claims.
    same: bool,
}

async fn seen(tx: &mut Tx, client: &str, all: bool) -> Result<Vec<Seen>> {
    let rows = sqlx::query(
        "SELECT * FROM (SELECT n.account_id, n.is_there, n.open, n.claims::text AS claims, k.told_open, k.told_gone, \
                               k.told IS NOT DISTINCT FROM md5(n.claims::text) AS same \
                        FROM known_accounts($1, $2) n JOIN client_accounts k \
                          ON k.tenant_id = $1 AND k.client_id = $2 AND k.account_id = n.account_id) s \
         WHERE $3 OR CASE WHEN is_there THEN open <> told_open OR NOT same ELSE NOT told_gone END \
         ORDER BY account_id",
    )
    .bind(tx.tenant().0)
    .bind(client)
    .bind(all)
    .fetch_all(tx.on())
    .await?;
    let read = |row: &PgRow| {
        Ok(Seen {
            account: row.try_get("account_id")?,
            there: row.try_get("is_there")?,
            open: row.try_get("open")?,
            claims: serde_json::from_str(row.try_get("claims")?)?,
            told_open: row.try_get("told_open")?,
            same: row.try_get("same")?,
        })
    };
    rows.iter().map(read).collect()
}

/// Remembers that the program knows all this now.
async fn told(tx: &mut Tx, client: &str, all: &[Seen]) -> Result<()> {
    let (there, gone): (Vec<_>, Vec<_>) = all.iter().partition(|s| s.there);
    let ids = |of: &[&Seen]| of.iter().map(|s| s.account).collect::<Vec<_>>();
    sqlx::query(
        "UPDATE client_accounts k SET told_open = u.open, told = md5(u.claims::jsonb::text) \
         FROM unnest($3::uuid[], $4::boolean[], $5::text[]) AS u (id, open, claims) \
         WHERE k.tenant_id = $1 AND k.client_id = $2 AND k.account_id = u.id",
    )
    .bind(tx.tenant().0)
    .bind(client)
    .bind(ids(&there))
    .bind(there.iter().map(|s| s.open).collect::<Vec<_>>())
    .bind(
        there
            .iter()
            .map(|s| s.claims.to_string())
            .collect::<Vec<_>>(),
    )
    .execute(tx.on())
    .await?;
    sqlx::query(
        "UPDATE client_accounts SET told_gone = true \
         WHERE tenant_id = $1 AND client_id = $2 AND account_id = ANY($3) AND NOT told_gone",
    )
    .bind(tx.tenant().0)
    .bind(client)
    .bind(ids(&gone))
    .execute(tx.on())
    .await?;
    Ok(())
}

async fn write(
    tx: &mut Tx,
    client: &str,
    (number, kind, now): (Option<i64>, &str, Time),
    account: Option<Uuid>,
    detail: &Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO events (tenant_id, client_id, number, kind, at, account_id, detail) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb)",
    )
    .bind(tx.tenant().0)
    .bind(client)
    .bind(number)
    .bind(kind)
    .bind(now)
    .bind(account)
    .bind(detail.to_string())
    .execute(tx.on())
    .await?;
    Ok(())
}

/// Writes what has become of the accounts since the program was told.
async fn look(tx: &mut Tx, client: &str, mut last: i64, now: Time) -> Result<i64> {
    let all = seen(tx, client, false).await?;
    if all.is_empty() {
        return Ok(last);
    }
    let nothing = json!({});
    for s in &all {
        let news = match (s.there, s.told_open, s.open) {
            (false, ..) => Some("gone"),
            (true, true, false) => Some("closed"),
            (true, false, true) => Some("opened"),
            _ => None,
        };
        let changed = s.there && !s.same && s.claims != nothing;
        for (kind, detail) in [(news, &nothing), (changed.then_some("changed"), &s.claims)] {
            if let Some(kind) = kind {
                last += 1;
                write(tx, client, (Some(last), kind, now), Some(s.account), detail).await?;
            }
        }
    }
    told(tx, client, &all).await?;
    Ok(last)
}

fn text(of: &Value, name: &str) -> Option<String> {
    of[name].as_str().map(str::to_owned)
}

fn shown(claims: &Value) -> Shown {
    Shown {
        name: text(claims, "name"),
        username: text(claims, "preferred_username"),
        language: text(claims, "locale"),
        email: text(claims, "email"),
    }
}

fn event(row: &PgRow) -> Result<Event> {
    let detail: Value = serde_json::from_str(row.try_get("detail")?)?;
    let sid = || row.try_get::<Uuid, _>("sid");
    Ok(Event {
        number: row.try_get("number")?,
        at: row.try_get("at")?,
        account: row.try_get("account_id")?,
        what: match row.try_get("kind")? {
            "established" => What::Established {
                sid: sid()?,
                txn: text(&detail, "txn"),
                acr: text(&detail, "acr").unwrap_or_default(),
                amr: serde_json::from_value(detail["amr"].clone()).unwrap_or_default(),
            },
            "ended" => What::Ended { sid: sid()? },
            "closed" => What::Closed,
            "opened" => What::Opened,
            "gone" => What::Gone,
            "changed" => What::Changed(shown(&detail)),
            "check" => What::Check(text(&detail, "state")),
            other => return Err(std::io::Error::other(format!("unknown event {other:?}")).into()),
        },
    })
}

/// What the program says about the accounts that it has. Whoever has signed in
/// there just now may not be on its list yet; whoever signed in to take an
/// account back is missing for good.
async fn told_by(tx: &mut Tx, client: &str, known: &Known, old: Time, now: Time) -> Result<()> {
    let t = tx.tenant();
    if known.all_accounts {
        let cleared: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM client_accounts k WHERE tenant_id = $1 AND client_id = $2 AND account_id <> ALL($3) \
             AND NOT EXISTS (SELECT FROM accounts a WHERE a.tenant_id = $1 AND a.id = k.account_id) \
             RETURNING account_id",
        )
        .bind(t.0)
        .bind(client)
        .bind(&known.accounts)
        .fetch_all(tx.on())
        .await?;
        for account in cleared {
            let mut note = Origin::clockwork().note(now, "account.cleared", "account", account);
            note.after = Some(format!("client:{client}"));
            tx.note(&note).await?;
        }
        sqlx::query(
            "DELETE FROM client_accounts k WHERE tenant_id = $1 AND client_id = $2 \
             AND since < $3 AND account_id <> ALL($4) \
             AND NOT EXISTS (SELECT FROM service_sessions s WHERE s.tenant_id = $1 \
                             AND s.client_id = $2 AND s.account_id = k.account_id \
                             AND NOT EXISTS (SELECT FROM codes c WHERE c.tenant_id = $1 \
                                             AND c.sid = s.id AND c.purpose = 'separate'))",
        )
        .bind(t.0)
        .bind(client)
        .bind(old)
        .bind(&known.accounts)
        .execute(tx.on())
        .await?;
    }
    if let Some(some) = &known.administrators {
        // Only of people who were there: a program can name anybody, and whoever
        // administers something has stricter rules (T18).
        let changed: Vec<(Uuid, bool)> = sqlx::query_as(
            "UPDATE client_accounts SET administrative = account_id = ANY($3) \
             WHERE tenant_id = $1 AND client_id = $2 AND scopes <> '{}' \
             AND administrative <> (account_id = ANY($3)) RETURNING account_id, administrative",
        )
        .bind(t.0)
        .bind(client)
        .bind(some)
        .fetch_all(tx.on())
        .await?;
        for (account, yes) in changed {
            let mut note = Origin::clockwork().note(now, "account.told_duties", "account", account);
            let what = Some(format!("client:{client}"));
            (note.before, note.after) = if yes { (None, what) } else { (what, None) };
            tx.note(&note).await?;
        }
    }
    sqlx::query(
        "UPDATE streams SET kept_there = $3, names_all = $4 WHERE tenant_id = $1 AND client_id = $2 \
         AND (kept_there, names_all) IS DISTINCT FROM ($3, $4)",
    )
    .bind(t.0)
    .bind(client)
    .bind(known.kept_there)
    .bind(known.all_accounts)
    .execute(tx.on())
    .await?;
    Ok(())
}

#[async_trait]
impl stream::Store for Store {
    async fn take(
        &self,
        t: TenantId,
        client: &str,
        done: &[i64],
        most: usize,
        now: Time,
    ) -> Result<Option<Batch>> {
        let mut tx = self.0.tenant(t).await?;
        let Some((id, before)) = lock(&mut tx, client, now).await? else {
            return Ok(None);
        };
        if !done.is_empty() {
            let drop = "DELETE FROM events \
                        WHERE tenant_id = $1 AND client_id = $2 AND number = ANY($3)";
            let drop = sqlx::query(drop).bind(t.0).bind(client).bind(done);
            drop.execute(tx.on()).await?;
        }
        let last = number(&mut tx, client, before).await?;
        let last = look(&mut tx, client, last, now).await?;
        if last != before {
            last_is(&mut tx, client, last).await?;
        }
        // What has no number yet was written since `number`; it comes next time.
        let rows = sqlx::query(
            "SELECT number, kind, at, account_id, sid, detail::text AS detail FROM events \
             WHERE tenant_id = $1 AND client_id = $2 AND number IS NOT NULL ORDER BY number LIMIT $3",
        )
        .bind(t.0)
        .bind(client)
        .bind(i64::try_from(most)? + 1)
        .fetch_all(tx.on())
        .await?;
        let batch = Batch {
            epoch: epoch(&mut tx).await?,
            stream: id,
            last,
            events: rows.iter().take(most).map(event).collect::<Result<_>>()?,
            more: rows.len() > most,
        };
        tx.commit().await?;
        Ok(Some(batch))
    }

    async fn compare(
        &self,
        t: TenantId,
        client: &str,
        known: &Known,
        id: Uuid,
        old: Time,
        now: Time,
    ) -> Result<Picture> {
        let mut tx = self.0.tenant(t).await?;
        let (id, last): (Uuid, i64) = sqlx::query_as(
            "INSERT INTO streams (tenant_id, client_id, id, last, opened_at, asked_at) \
             VALUES ($1, $2, $3, $4, $5, $5) \
             ON CONFLICT (tenant_id, client_id) DO UPDATE SET asked_at = $5 RETURNING id, last",
        )
        .bind(t.0)
        .bind(client)
        .bind(id)
        .bind(first(now))
        .bind(now)
        .fetch_one(tx.on())
        .await?;
        sqlx::query(
            "DELETE FROM service_sessions WHERE tenant_id = $1 AND client_id = $2 AND live \
             AND created_at < $3 AND id <> ALL($4)",
        )
        .bind(t.0)
        .bind(client)
        .bind(old)
        .bind(&known.sessions)
        .execute(tx.on())
        .await?;
        let last = number(&mut tx, client, last).await?;
        last_is(&mut tx, client, last).await?;
        // What is written from here on may be in the picture already. It comes
        // once more with a number of its own, and changes nothing then.
        sqlx::query(
            "DELETE FROM events WHERE tenant_id = $1 AND client_id = $2 AND number IS NOT NULL",
        )
        .bind(t.0)
        .bind(client)
        .execute(tx.on())
        .await?;
        sqlx::query(
            "INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since) \
             SELECT $1, $2, id, '{}', $4 FROM accounts WHERE tenant_id = $1 AND id = ANY($3) \
             ON CONFLICT DO NOTHING",
        )
        .bind(t.0)
        .bind(client)
        .bind(&known.accounts)
        .bind(now)
        .execute(tx.on())
        .await?;
        if known.all_accounts {
            // An old backup was put back there: they are gone, and there again.
            sqlx::query(
                "INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since) \
                 SELECT $1, $2, account_id, '{}', $4 FROM gone_accounts \
                 WHERE tenant_id = $1 AND account_id = ANY($3) ON CONFLICT DO NOTHING",
            )
            .bind(t.0)
            .bind(client)
            .bind(&known.accounts)
            .bind(now)
            .execute(tx.on())
            .await?;
        }
        told_by(&mut tx, client, known, old, now).await?;
        let rows = sqlx::query(
            "SELECT s.id, s.account_id, s.acr, s.amr, s.live, c.nonce FROM service_sessions s \
             LEFT JOIN codes c ON c.tenant_id = s.tenant_id AND c.sid = s.id \
             WHERE s.tenant_id = $1 AND s.client_id = $2 ORDER BY s.id",
        )
        .bind(t.0)
        .bind(client)
        .fetch_all(tx.on())
        .await?;
        let held: HashSet<Uuid> = known.sessions.iter().copied().collect();
        let session = |row: &PgRow| {
            let sid = row.try_get("id")?;
            // One that the program does not name has just begun, and its
            // announcement was taken away above: this is it once more. The
            // callback may be waiting for it.
            let live = row.try_get("live")? && held.contains(&sid);
            let txn: Option<String> = row.try_get("nonce")?;
            Ok(Session {
                sid,
                account: row.try_get("account_id")?,
                acr: row.try_get("acr")?,
                amr: row.try_get("amr")?,
                txn: txn.filter(|_| !live),
                live,
            })
        };
        let all = seen(&mut tx, client, true).await?;
        told(&mut tx, client, &all).await?;
        let state = |s: &Seen| match (s.there, s.open) {
            (false, _) => State::Gone,
            (true, true) => State::Open,
            (true, false) => State::Closed,
        };
        let some = |s: &Seen| (s.claims != json!({})).then(|| shown(&s.claims));
        let mut accounts: Vec<_> = all.iter().map(|s| (s.account, state(s), some(s))).collect();
        // A set, as a program can name a hundred thousand (T28).
        let mut named: HashSet<Uuid> = all.iter().map(|s| s.account).collect();
        let mut others = known.accounts.clone();
        others.retain(|asked| named.insert(*asked));
        let gone: Vec<Uuid> = sqlx::query_scalar(
            "SELECT account_id FROM gone_accounts WHERE tenant_id = $1 AND account_id = ANY($2)",
        )
        .bind(t.0)
        .bind(&others)
        .fetch_all(tx.on())
        .await?;
        let gone: HashSet<Uuid> = gone.into_iter().collect();
        for asked in others {
            let state = match gone.contains(&asked) {
                true => State::Gone,
                false => State::Unknown,
            };
            accounts.push((asked, state, None));
        }
        let picture = Picture {
            epoch: epoch(&mut tx).await?,
            stream: id,
            number: last,
            sessions: rows.iter().map(session).collect::<Result<_>>()?,
            accounts,
        };
        tx.commit().await?;
        Ok(picture)
    }

    async fn open(&self, t: TenantId, client: &str, id: Uuid, now: Time) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let new = sqlx::query(
            "INSERT INTO streams (tenant_id, client_id, id, last, opened_at, asked_at) \
             VALUES ($1, $2, $3, $4, $5, $5) ON CONFLICT DO NOTHING",
        )
        .bind(t.0)
        .bind(client)
        .bind(id)
        .bind(first(now))
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await?;
        Ok(new.rows_affected() == 1)
    }

    async fn stream(&self, t: TenantId, client: &str) -> Result<Option<Stream>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query(
            "SELECT id, last, asked_at, verified_at FROM streams WHERE tenant_id = $1 AND client_id = $2",
        )
        .bind(t.0)
        .bind(client)
        .fetch_optional(tx.on())
        .await?;
        let read = |row: PgRow| {
            Ok(Stream {
                id: row.try_get("id")?,
                last: row.try_get("last")?,
                asked_at: row.try_get("asked_at")?,
                verified_at: row.try_get("verified_at")?,
            })
        };
        row.map(read).transpose()
    }

    async fn close(&self, t: TenantId, client: &str) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query("DELETE FROM streams WHERE tenant_id = $1 AND client_id = $2")
            .bind(t.0)
            .bind(client)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }

    async fn check(
        &self,
        t: TenantId,
        client: &str,
        state: Option<&str>,
        before: Time,
        now: Time,
    ) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let due = sqlx::query(
            "UPDATE streams SET verified_at = $4 WHERE tenant_id = $1 AND client_id = $2 \
             AND (verified_at IS NULL OR verified_at <= $3)",
        )
        .bind(t.0)
        .bind(client)
        .bind(before)
        .bind(now)
        .execute(tx.on())
        .await?;
        if due.rows_affected() == 0 {
            return Ok(false);
        }
        let detail = state.map_or(json!({}), |s| json!({ "state": s }));
        write(&mut tx, client, (None, "check", now), None, &detail).await?;
        sqlx::query("SELECT pg_notify('events', $1)")
            .bind(t.0.to_string())
            .execute(tx.on())
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn administrative(&self, t: TenantId, account: Uuid) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let found = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM client_accounts \
                            WHERE tenant_id = $1 AND account_id = $2 AND administrative)",
        );
        Ok(found.bind(t.0).bind(account).fetch_one(tx.on()).await?)
    }

    async fn open_deletions(&self, t: TenantId) -> Result<Vec<OpenDeletions>> {
        let mut tx = self.0.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT * FROM (SELECT k.client_id, k.account_id, coalesce(g.at, k.since) AS at, s.names_all, \
                                   count(*) OVER (PARTITION BY k.client_id) AS count, \
                                   row_number() OVER (PARTITION BY k.client_id \
                                                      ORDER BY coalesce(g.at, k.since), k.account_id) AS n \
                            FROM client_accounts k \
                            LEFT JOIN accounts a ON a.tenant_id = k.tenant_id AND a.id = k.account_id \
                            LEFT JOIN gone_accounts g ON g.tenant_id = k.tenant_id AND g.account_id = k.account_id \
                            LEFT JOIN streams s ON s.tenant_id = k.tenant_id AND s.client_id = k.client_id \
                            WHERE k.tenant_id = $1 AND a.id IS NULL) o \
             WHERE n <= $2 ORDER BY client_id, n",
        )
        .bind(t.0)
        .bind(SHOWN)
        .fetch_all(tx.on())
        .await?;
        let mut all: Vec<OpenDeletions> = vec![];
        for row in &rows {
            let client: String = row.try_get("client_id")?;
            let one = (row.try_get("account_id")?, row.try_get("at")?);
            match all.last_mut() {
                Some(last) if last.client == client => last.accounts.push(one),
                _ => all.push(OpenDeletions {
                    client,
                    clearing_up: match row.try_get("names_all")? {
                        Some(true) => ClearingUp::Said,
                        Some(false) => ClearingUp::NotSaid,
                        None => ClearingUp::NotHeard,
                    },
                    count: row.try_get("count")?,
                    accounts: vec![one],
                }),
            }
        }
        Ok(all)
    }

    async fn close_deletion(
        &self,
        t: TenantId,
        client: &str,
        account: Uuid,
        note: &Note,
    ) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let closed = sqlx::query(
            "DELETE FROM client_accounts WHERE tenant_id = $1 AND client_id = $2 AND account_id = $3 \
             AND NOT EXISTS (SELECT FROM accounts WHERE tenant_id = $1 AND id = $3)",
        )
        .bind(t.0)
        .bind(client)
        .bind(account)
        .execute(tx.on())
        .await?;
        if closed.rows_affected() == 0 {
            return Ok(false);
        }
        tx.note(note).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn tidy(&self, t: TenantId, before: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query(
            "DELETE FROM streams s WHERE tenant_id = $1 AND (asked_at <= $2 OR EXISTS \
                 (SELECT FROM events e WHERE e.tenant_id = $1 AND e.client_id = s.client_id AND e.at <= $2))",
        )
        .bind(t.0)
        .bind(before)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use idp_core::kernel::{Admin, Duration, Kind};
    use idp_core::stream::Store as _;

    use super::*;
    use crate::db::testdb;
    use crate::now;

    async fn run(db: &Db, t: TenantId, sql: &'static str, ids: &[Uuid]) {
        let mut tx = db.tenant(t).await.unwrap();
        for one in sql.split(';') {
            let mut query = sqlx::query(one).bind(t.0);
            for id in ids.iter().take(one.matches('$').count().min(ids.len())) {
                query = query.bind(id);
            }
            query.execute(tx.on()).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    /// Somebody with an address, a session here, and a program for everybody.
    async fn world(db: &Db, name: &str) -> (TenantId, Uuid) {
        sqlx::query("INSERT INTO installation (proof) VALUES ('') ON CONFLICT DO NOTHING")
            .execute(db.no_tenant())
            .await
            .unwrap();
        let (t, ada) = (testdb::tenant(db, name).await, Uuid::now_v7());
        run(
            db,
            t,
            "INSERT INTO accounts (tenant_id, id, version, state, name, is_admin, created_at) \
                 VALUES ($1, $2, 1, 'active', 'Ada', false, now()); \
             INSERT INTO addresses (tenant_id, id, account_id, email, confirmed_at, is_primary) \
                 VALUES ($1, $2, $2, 'ada@id.test', now(), true); \
             INSERT INTO sessions (tenant_id, id, account_id, token, created_at, used_at, expires_at, \
                                   signed_in_at, methods, browser, address) \
                 VALUES ($1, $2, $2, uuid_send($2), now(), now(), now(), now(), '{password}', '', '')",
            &[ada],
        )
        .await;
        run(
            db,
            t,
            "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                  algorithm, proof, pkce_optional, created_at) \
             VALUES ($1, 'wiki', 1, 'Wiki', '{}', '{}', true, 'ES256', 'key', false, now())",
            &[],
        )
        .await;
        (t, ada)
    }

    /// Offers a session at the program, as `provider::Store::offer` does.
    const OFFER: &str = "INSERT INTO service_sessions (tenant_id, id, session_id, account_id, client_id, \
             live, acr, amr, signed_in_at, created_at, expires_at) \
         VALUES ($1, $3, $2, $2, 'wiki', false, 'phr', '{swk}', now(), now(), now()); \
         INSERT INTO codes (tenant_id, code, sid, redirect, nonce, scopes, expires_at) \
         SELECT $1, uuid_send($3), $3, '', 'n-' || $3, '{openid}', now() WHERE $2 = $2";
    const REDEEM: &str = "UPDATE service_sessions SET live = true WHERE tenant_id = $1 AND id = $3 AND $2 = $2; \
         INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since) \
         VALUES ($1, 'wiki', $2, '{openid,email,profile}', now()) ON CONFLICT DO NOTHING";

    fn kinds(b: &Batch) -> Vec<&'static str> {
        let name = |e: &Event| match e.what {
            What::Established { .. } => "established",
            What::Ended { .. } => "ended",
            What::Closed => "closed",
            What::Opened => "opened",
            What::Gone => "gone",
            What::Changed(_) => "changed",
            What::Check(_) => "check",
        };
        b.events.iter().map(name).collect()
    }

    /// FR-102, FR-104: what a program hears, in order, until it has taken it.
    #[tokio::test]
    async fn events_stay_until_they_are_taken() {
        testdb::with(async |db| {
            let (t, ada) = world(&db, "a").await;
            let s = Store(db.clone());
            assert_eq!(s.take(t, "wiki", &[], 10, now()).await.unwrap(), None);
            let (sid, id) = (Uuid::now_v7(), Uuid::now_v7());
            // Nobody listens yet: nothing is kept for them.
            run(&db, t, OFFER, &[ada, Uuid::now_v7()]).await;
            run(
                &db,
                t,
                "DELETE FROM service_sessions WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert!(s.open(t, "wiki", id, now()).await.unwrap());
            assert!(!s.open(t, "wiki", sid, now()).await.unwrap());
            let take = async |done: &[i64]| {
                let batch = s.take(t, "wiki", done, 10, now()).await.unwrap();
                batch.unwrap()
            };
            let start = take(&[]).await.last;

            run(&db, t, OFFER, &[ada, sid]).await;
            let batch = take(&[]).await;
            assert_eq!(
                (batch.stream, batch.last, batch.more),
                (id, start + 1, false)
            );
            let begun = What::Established {
                sid,
                txn: Some(format!("n-{sid}")),
                acr: "phr".into(),
                amr: vec!["swk".into()],
            };
            assert_eq!(batch.events[0].what, begun);
            assert_eq!(batch.events[0].account, Some(ada));
            assert_eq!(take(&[]).await.events, batch.events, "nobody has taken it");

            // The first sign-in: from now on it hears of the account.
            run(&db, t, REDEEM, &[ada, sid]).await;
            let batch = take(&[start + 1]).await;
            assert_eq!(kinds(&batch), ["changed"]);
            let claims = Shown {
                name: Some("Ada".into()),
                username: None,
                language: None,
                email: Some("ada@id.test".into()),
            };
            assert_eq!(batch.events[0].what, What::Changed(claims));
            assert_eq!(take(&[start + 2]).await.events, []);

            // FR-1710, FR-1711: what somebody says at idp for this program. The
            // address goes with its row, and the primary one is back.
            let (language, email) = (Some("de"), Some("second@id.test"));
            for (sql, language, email) in [
                ("UPDATE accounts SET language = 'de' WHERE tenant_id = $1", language, Some("ada@id.test")),
                (
                    "INSERT INTO addresses (tenant_id, id, account_id, email, confirmed_at, is_primary) \
                         VALUES ($1, $3, $2, 'second@id.test', now(), false); \
                     INSERT INTO program_addresses (tenant_id, client_id, account_id, address_id) \
                         VALUES ($1, 'wiki', $2, $3)",
                    language,
                    email,
                ),
                (
                    "DELETE FROM addresses WHERE tenant_id = $1 AND NOT is_primary; \
                     UPDATE accounts SET language = NULL WHERE tenant_id = $1",
                    None,
                    Some("ada@id.test"),
                ),
            ] {
                run(&db, t, sql, &[ada, sid]).await;
                let batch = take(&[]).await;
                assert_eq!(kinds(&batch), ["changed"], "{sql}");
                let What::Changed(claims) = &batch.events[0].what else {
                    unreachable!()
                };
                assert_eq!((claims.language.as_deref(), claims.email.as_deref()), (language, email));
                take(&[batch.events[0].number]).await;
            }

            // Suspended: the session ends in the same moment.
            for (sql, expected) in [
                (
                    "UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1; \
                     DELETE FROM sessions WHERE tenant_id = $1",
                    &["ended", "closed"][..],
                ),
                (
                    "UPDATE accounts SET state = 'active' WHERE tenant_id = $1; \
                     UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1",
                    &[],
                ),
                (
                    "UPDATE accounts SET state = 'active', name = 'Eve' WHERE tenant_id = $1",
                    &["opened", "changed"],
                ),
                // Not allowed there any more is the same for the program (P4).
                (
                    "UPDATE clients SET everybody = false WHERE tenant_id = $1",
                    &["closed"],
                ),
                ("DELETE FROM accounts WHERE tenant_id = $1", &["gone"]),
                ("SELECT $1", &[]),
            ] {
                run(&db, t, sql, &[]).await;
                let batch = take(&[]).await;
                assert_eq!(kinds(&batch), expected, "{sql}");
                let numbers: Vec<i64> = batch.events.iter().map(|e| e.number).collect();
                take(&numbers).await;
            }
            let before = now() - Duration::MINUTE;
            assert!(s.check(t, "wiki", Some("x"), before, now()).await.unwrap());
            assert!(!s.check(t, "wiki", None, before, now()).await.unwrap());
            assert_eq!(
                take(&[]).await.events[0].what,
                What::Check(Some("x".into()))
            );

            // Nobody took it for too long.
            s.tidy(t, now()).await.unwrap();
            assert_eq!(s.take(t, "wiki", &[], 10, now()).await.unwrap(), None);
        })
        .await;
    }

    /// FR-102: numbers without a gap, and nobody waits for anybody.
    #[tokio::test]
    async fn fifty_at_once() {
        testdb::with(async |db| {
            let (t, ada) = world(&db, "a").await;
            let s = std::sync::Arc::new(Store(db.clone()));
            s.open(t, "wiki", ada, now()).await.unwrap();
            let start = s.stream(t, "wiki").await.unwrap().unwrap().last;
            let work = (0..50).map(|_| {
                let (db, s) = (db.clone(), s.clone());
                tokio::spawn(async move {
                    let sid = Uuid::now_v7();
                    run(&db, t, OFFER, &[ada, sid]).await;
                    // All of them, so that it meets what others write meanwhile.
                    let taken = s.take(t, "wiki", &[], 1000, now()).await;
                    let taken = taken.unwrap().unwrap();
                    assert!(taken.last > start);
                    run(
                        &db,
                        t,
                        "DELETE FROM service_sessions WHERE tenant_id = $1 AND id = $2",
                        &[sid],
                    )
                    .await;
                })
            });
            for one in work.collect::<Vec<_>>() {
                one.await.unwrap();
            }
            let all = s.take(t, "wiki", &[], 1000, now()).await.unwrap().unwrap();
            let numbers: Vec<i64> = all.events.iter().map(|e| e.number).collect();
            assert_eq!(numbers, (start + 1..=start + 100).collect::<Vec<_>>());
            let mut begun = std::collections::BTreeSet::new();
            for e in all.events {
                match e.what {
                    What::Established { sid, .. } => assert!(begun.insert(sid)),
                    What::Ended { sid } => assert!(begun.remove(&sid), "over before it began"),
                    other => panic!("{other:?}"),
                }
            }
            assert!(begun.is_empty());
        })
        .await;
    }

    /// A program that closes its stream holds nobody up who signs in or out.
    #[tokio::test]
    async fn a_stream_that_goes_takes_nobody_along() {
        testdb::with(async |db| {
            let (t, ada) = world(&db, "a").await;
            let s = Store(db.clone());
            let [old, new] = [(); 2].map(|()| Uuid::now_v7());
            run(&db, t, OFFER, &[ada, old]).await;
            s.open(t, "wiki", ada, now()).await.unwrap();
            let mut going = db.tenant(t).await.unwrap();
            let close = sqlx::query("DELETE FROM streams WHERE client_id = 'wiki'");
            close.execute(going.on()).await.unwrap();
            let end = "DELETE FROM service_sessions WHERE tenant_id = $1 AND id = $2";
            let both = [(OFFER, vec![ada, new]), (end, vec![old])].map(|(sql, ids)| {
                let db = db.clone();
                tokio::spawn(async move { run(&db, t, sql, &ids).await })
            });
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            assert!(both.iter().all(|b| !b.is_finished()), "they wait for it");
            going.commit().await.unwrap();
            for one in both {
                one.await.expect("and go on without it");
            }
            assert!(s.stream(t, "wiki").await.unwrap().is_none());
        })
        .await;
    }

    /// FR-109: everything as of a number, whatever was lost.
    #[tokio::test]
    async fn a_comparison() {
        testdb::with(async |db| {
            let (t, ada) = world(&db, "a").await;
            let s = Store(db.clone());
            let [old, kept, offered, redeemed, stranger] = [(); 5].map(|()| Uuid::now_v7());
            for sid in [old, kept] {
                run(&db, t, OFFER, &[ada, sid]).await;
                run(&db, t, REDEEM, &[ada, sid]).await;
            }
            run(&db, t, "UPDATE service_sessions SET created_at = now() - interval '1 hour' WHERE tenant_id = $1", &[]).await;
            run(&db, t, OFFER, &[ada, offered]).await;
            // Its code is redeemed, and the program has not heard of it yet.
            run(&db, t, OFFER, &[ada, redeemed]).await;
            run(&db, t, REDEEM, &[ada, redeemed]).await;
            let known = Known {
                sessions: vec![kept, stranger],
                accounts: vec![ada, stranger, stranger],
                ..Known::default()
            };
            let compare = async || {
                let old = now() - Duration::minutes(6);
                s.compare(t, "wiki", &known, Uuid::now_v7(), old, now()).await.unwrap()
            };
            let p = compare().await;
            let sids: Vec<_> = p.sessions.iter().map(|s| (s.sid, s.live, s.txn.is_some())).collect();
            assert_eq!(sids, [(kept, true, false), (offered, false, true), (redeemed, false, true)]);
            let states: Vec<_> = p.accounts.iter().map(|(id, s, c)| (*id, *s, c.is_some())).collect();
            assert_eq!(states, [(ada, State::Open, true), (stranger, State::Unknown, false)]);
            // All of it is known now; the next one is the next number.
            let next = s.take(t, "wiki", &[], 10, now()).await.unwrap().unwrap();
            assert_eq!((next.last, next.events), (p.number, vec![]));

            run(&db, t, "UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1", &[]).await;
            let again = compare().await;
            assert_eq!((again.stream, again.accounts[0].1), (p.stream, State::Closed));
            run(&db, t, "DELETE FROM accounts WHERE tenant_id = $1", &[]).await;
            for _ in 0..2 {
                assert_eq!(compare().await.accounts[0].1, State::Gone);
            }

            // Opened anew, the numbers go on upwards.
            s.close(t, "wiki").await.unwrap();
            assert!(compare().await.number >= p.number);
        })
        .await;
    }

    /// FR-212, FR-215, FR-216: who administers something there, who is not
    /// connected any more, and how many it still keeps.
    #[tokio::test]
    async fn what_a_program_says_of_its_accounts() {
        testdb::with(async |db| {
            let (t, ada) = world(&db, "a").await;
            let (s, sid) = (Store(db.clone()), Uuid::now_v7());
            run(&db, t, OFFER, &[ada, sid]).await;
            run(&db, t, REDEEM, &[ada, sid]).await;
            let compare = async |known: Known| {
                let old = now() - Duration::minutes(6);
                let p = s
                    .compare(t, "wiki", &known, Uuid::now_v7(), old, now())
                    .await;
                p.unwrap().accounts.len()
            };
            let kept = async || {
                let mut tx = db.tenant(t).await.unwrap();
                let n = sqlx::query_scalar::<_, Option<i64>>("SELECT kept_there FROM streams");
                n.fetch_one(tx.on()).await.unwrap()
            };
            assert!(!s.administrative(t, ada).await.unwrap());
            let says = |administrators, kept_there| Known {
                sessions: vec![sid],
                accounts: vec![ada],
                all_accounts: true,
                administrators,
                kept_there,
            };
            compare(says(Some(vec![ada]), Some(3))).await;
            assert!(s.administrative(t, ada).await.unwrap());
            assert_eq!(kept().await, Some(3i64));
            compare(says(None, None)).await;
            assert!(s.administrative(t, ada).await.unwrap(), "it did not say");
            assert_eq!(kept().await, None);
            compare(says(Some(vec![]), None)).await;
            assert!(!s.administrative(t, ada).await.unwrap());
            let log = "SELECT concat(before, '>', after) FROM audit \
                       WHERE action = 'account.told_duties' ORDER BY number";
            let mut tx = db.tenant(t).await.unwrap();
            let log: Vec<String> = sqlx::query_scalar(log).fetch_all(tx.on()).await.unwrap();
            assert_eq!(log, [">client:wiki", "client:wiki>"], "and who said so");

            // Somebody who was never there: the program can name them, no more.
            let bob = Uuid::now_v7();
            run(
                &db,
                t,
                "INSERT INTO accounts (tenant_id, id, version, state, name, is_admin, created_at) \
                 VALUES ($1, $2, 1, 'active', 'Bob', false, now())",
                &[bob],
            )
            .await;
            let named = Known {
                accounts: vec![ada, bob],
                ..says(Some(vec![bob]), None)
            };
            assert_eq!(compare(named).await, 2);
            assert!(!s.administrative(t, bob).await.unwrap());
            run(
                &db,
                t,
                "DELETE FROM accounts WHERE tenant_id = $1 AND id = $2",
                &[bob],
            )
            .await;
            compare(says(None, None)).await;

            // Its own again: but not while somebody is on the way there, or
            // was there just now, or if it does not say which it has.
            let none = |all_accounts| Known {
                all_accounts,
                ..Known::default()
            };
            run(
                &db,
                t,
                "UPDATE client_accounts SET since = now() - interval '1 hour' WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert_eq!(compare(none(true)).await, 1, "signed in there");
            let mine = Known {
                accounts: vec![ada],
                ..none(true)
            };
            run(
                &db,
                t,
                "UPDATE codes SET purpose = 'separate' WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert_eq!(compare(mine).await, 1, "not taken back yet");
            assert_eq!(compare(none(true)).await, 0, "that was to take it back");
            run(
                &db,
                t,
                "UPDATE codes SET purpose = NULL WHERE tenant_id = $1",
                &[],
            )
            .await;
            run(&db, t, REDEEM, &[ada, sid]).await;
            run(
                &db,
                t,
                "UPDATE client_accounts SET since = now() - interval '1 hour' WHERE tenant_id = $1",
                &[],
            )
            .await;
            run(
                &db,
                t,
                "DELETE FROM service_sessions WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert_eq!(compare(none(false)).await, 1);
            assert_eq!(compare(none(true)).await, 0);
        })
        .await;
    }

    /// FR-1801 to FR-1806: whoever is gone stays open at a program until it has
    /// cleared up, and is gone again if an old backup brings them back there.
    #[tokio::test]
    async fn who_is_gone_stays_open_until_the_program_has_cleared_up() {
        testdb::with(async |db| {
            let (t, ada) = world(&db, "a").await;
            let s = Store(db.clone());
            let compare = async |all_accounts, accounts: &[Uuid]| {
                let known = Known {
                    accounts: accounts.to_vec(),
                    all_accounts,
                    ..Known::default()
                };
                let (id, old) = (Uuid::now_v7(), now() - Duration::minutes(6));
                let p = s.compare(t, "wiki", &known, id, old, now()).await;
                let accounts = p.unwrap().accounts.into_iter();
                accounts.map(|(id, is, _)| (id, is)).collect::<Vec<_>>()
            };
            let open = async || {
                let all = s.open_deletions(t).await.unwrap();
                let one = |o: OpenDeletions| {
                    let ids: Vec<Uuid> = o.accounts.iter().map(|(id, _)| *id).collect();
                    (o.client, o.clearing_up, o.count, ids)
                };
                all.into_iter().map(one).collect::<Vec<_>>()
            };
            let at_wiki = |how| vec![("wiki".to_owned(), how, 1, vec![ada])];
            let (sid, stranger) = (Uuid::now_v7(), Uuid::now_v7());
            run(&db, t, OFFER, &[ada, sid]).await;
            run(&db, t, REDEEM, &[ada, sid]).await;
            assert_eq!(compare(true, &[ada]).await, [(ada, State::Open)]);
            assert_eq!(open().await, []);

            // As `account::Store::remove` does it.
            run(
                &db,
                t,
                "DELETE FROM accounts WHERE tenant_id = $1 AND id = $2; \
                 INSERT INTO gone_accounts VALUES ($1, $2, now())",
                &[ada],
            )
            .await;
            assert_eq!(open().await, at_wiki(ClearingUp::Said));
            let heard = async || {
                let b = s.take(t, "wiki", &[], 9, now()).await.unwrap().unwrap();
                kinds(&b).iter().filter(|k| **k == "gone").count()
            };
            assert_eq!((heard().await, heard().await), (1, 1), "told once");
            assert_eq!(compare(true, &[ada]).await, [(ada, State::Gone)]);
            assert_eq!(heard().await, 0);
            assert_eq!(open().await, at_wiki(ClearingUp::Said), "still there");

            // It has cleared up, and a backup brings them back.
            for _ in 0..2 {
                assert_eq!(compare(true, &[]).await, []);
                assert_eq!(open().await, []);
                let back = compare(true, &[ada, stranger]).await;
                assert_eq!(back, [(ada, State::Gone), (stranger, State::Unknown)]);
                assert_eq!(open().await, at_wiki(ClearingUp::Said));
                assert_eq!(heard().await, 0, "the comparison has said it");
            }

            // Whoever does not name all says nothing about who is missing.
            let service = stream::Service {
                store: Arc::new(Store(db.clone())),
                now,
                new_id: Uuid::now_v7,
            };
            let admin = Admin {
                tenant: t,
                id: stranger,
                address: String::new(),
                seen: None,
            };
            let tick_off = async |client, id| {
                let done = service.close_deletion(&admin, client, id).await;
                done.map_err(|e| e.kind().unwrap())
            };
            assert_eq!(tick_off("wiki", ada).await, Err(Kind::Precondition));
            compare(false, &[]).await;
            assert_eq!(open().await, at_wiki(ClearingUp::NotSaid));
            assert_eq!(tick_off("wiki", stranger).await, Err(Kind::NotFound));
            assert_eq!(tick_off("files", ada).await, Err(Kind::NotFound));
            assert_eq!(tick_off("wiki", ada).await, Ok(()));
            assert_eq!(compare(false, &[ada]).await, [(ada, State::Gone)]);
            assert_eq!(open().await, [], "the kit names whom it was told of");

            // A program that asks nothing: open until somebody has looked.
            compare(true, &[ada]).await;
            s.close(t, "wiki").await.unwrap();
            s.tidy(t, now() + Duration::days(99)).await.unwrap();
            assert_eq!(open().await, at_wiki(ClearingUp::NotHeard));
            let log = "SELECT action || ' ' || object || ' ' || after FROM audit \
                       WHERE action LIKE 'account.%' ORDER BY number";
            let mut tx = db.tenant(t).await.unwrap();
            let log: Vec<String> = sqlx::query_scalar(log).fetch_all(tx.on()).await.unwrap();
            let said = |what| format!("account.{what} account:{ada} client:wiki");
            let [cleared, by_hand] = [said("cleared"), said("tick_off")];
            assert_eq!(log, [cleared.clone(), cleared, by_hand]);
        })
        .await;
    }

    /// FR-1810: whoever was gone before this version is known from the log.
    #[tokio::test]
    async fn the_migration() {
        testdb::empty(async |db| {
            db.migrate_to(26).await.unwrap();
            let (t, id) = (testdb::tenant(&db, "a").await, Uuid::now_v7());
            let mut tx = db.tenant(t).await.unwrap();
            for (action, id) in [("account.purge", id), ("account.leave", Uuid::now_v7())] {
                let note = Origin::clockwork().note(now(), action, "account", id);
                tx.note(&note).await.unwrap();
            }
            tx.commit().await.unwrap();
            db.migrate().await.unwrap();
            let mut tx = db.tenant(t).await.unwrap();
            let gone = sqlx::query_scalar::<_, Uuid>("SELECT account_id FROM gone_accounts");
            assert_eq!(gone.fetch_all(tx.on()).await.unwrap(), [id]);
        })
        .await;
    }

    #[tokio::test]
    async fn no_method_reaches_into_another_tenant() {
        testdb::with(async |db| {
            let (a, ada) = world(&db, "a").await;
            let (b, _) = world(&db, "b").await;
            let s = Store(db.clone());
            let [sid, eve] = [Uuid::now_v7(), Uuid::now_v7()];
            s.open(a, "wiki", ada, now()).await.unwrap();
            run(&db, a, OFFER, &[ada, sid]).await;
            run(&db, a, REDEEM, &[ada, sid]).await;
            run(
                &db,
                a,
                "DELETE FROM service_sessions WHERE tenant_id = $1",
                &[],
            )
            .await;

            assert_eq!(s.stream(b, "wiki").await.unwrap(), None);
            assert_eq!(s.take(b, "wiki", &[1], 9, now()).await.unwrap(), None);
            assert!(!s.check(b, "wiki", None, now(), now()).await.unwrap());
            let known = Known {
                sessions: vec![],
                accounts: vec![ada],
                ..Known::default()
            };
            let p = s
                .compare(b, "wiki", &known, ada, now(), now())
                .await
                .unwrap();
            assert_eq!(
                (p.sessions, p.accounts),
                (vec![], vec![(ada, State::Unknown, None)])
            );
            run(
                &db,
                a,
                "UPDATE client_accounts SET administrative = true WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert!(!s.administrative(b, ada).await.unwrap());
            run(
                &db,
                a,
                "INSERT INTO gone_accounts VALUES ($1, $2, now())",
                &[eve],
            )
            .await;
            run(
                &db,
                a,
                "INSERT INTO client_accounts VALUES ($1, 'wiki', $2, '{}', now())",
                &[eve],
            )
            .await;
            assert_eq!(s.open_deletions(b).await.unwrap(), []);
            let note = Origin::command().note(now(), "account.tick_off", "account", eve);
            let closed = s.close_deletion(b, "wiki", eve, &note).await.unwrap();
            assert!(!closed);
            let known = Known {
                accounts: vec![eve],
                all_accounts: true,
                ..Known::default()
            };
            let p = s.compare(b, "wiki", &known, ada, now(), now()).await;
            assert_eq!(p.unwrap().accounts, [(eve, State::Unknown, None)]);
            assert_eq!(s.open_deletions(a).await.unwrap().len(), 1);
            s.close(b, "wiki").await.unwrap();
            s.tidy(b, now() + Duration::DAY).await.unwrap();
            assert!(s.open(b, "wiki", ada, now()).await.unwrap());
            s.close(b, "wiki").await.unwrap();

            let all = s.take(a, "wiki", &[], 9, now()).await.unwrap().unwrap();
            assert_eq!(kinds(&all), ["established", "ended", "changed", "gone"]);
        })
        .await;
    }
}
