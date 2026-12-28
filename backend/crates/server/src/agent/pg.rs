//! Stores keys in PostgreSQL. Everything of a key hangs below it: whoever
//! deletes it, its owner or the program ends the rest in the same transaction.
//! Programs hear of it by triggers (migration 0021).

use idp_core::agent::{
    self, Added, Asking, Code, Key, KeyData, Level, Limit, MAX_OPEN, NO_LENGTH, Pair,
    REFRESHES_AN_HOUR, Refresh, Request, Rotated, Saved, Secret, Wish,
};
use idp_core::kernel::{
    Duration, Error, Kind, Note, Result, TenantId, Time, Uuid, async_trait, refusal,
};
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, Row};

use crate::db::{Db, Tx};

pub struct Store(pub Db);

/// An ended key can still be seen, and prolonged, for so long.
const SEEN: Duration = Duration::days(30);
/// A wish that nobody answers.
const FORGOTTEN: Duration = Duration::days(90);
/// Whoever comes with a used code ends the connection for so long.
const CODE_KEPT: Duration = Duration::DAY;
/// A refresh token after its use. Who comes with it then is told that it does not
/// count, but nobody is cut off any more.
const REMEMBERED: Duration = Duration::days(90);
/// An app that connected and never fetched its tokens.
const NEVER_CAME: Duration = Duration::HOUR;
/// So many access tokens of a connection count at once. One hour has room for
/// one; the others are for processes that fetch at the same time.
const ACCESS_AT_ONCE: i64 = 5;

/// Asks for keys with the names of their owners.
fn select(which: &'static str) -> AssertSqlSafe<String> {
    AssertSqlSafe(format!(
        "SELECT a.*, o.name AS owner_name FROM agents a \
         JOIN accounts o ON o.tenant_id = a.tenant_id AND o.id = a.account_id \
         WHERE a.tenant_id = $1 AND {which}"
    ))
}

fn level_word(level: Level) -> &'static str {
    match level {
        Level::Read => "read",
        Level::Change => "change",
    }
}

fn changed_meanwhile() -> Error {
    refusal(
        Kind::Conflict,
        "this key was changed meanwhile; load the page again",
    )
}

fn answered() -> Error {
    refusal(
        Kind::Conflict,
        "this was answered already; begin again in the app",
    )
}

fn key_gone() -> Error {
    refusal(Kind::NotFound, "this key is gone")
}

fn same_name(e: sqlx::Error) -> Error {
    match e {
        sqlx::Error::Database(e) if e.is_unique_violation() => {
            refusal(Kind::Exists, "you have a key with this name already")
        }
        e => e.into(),
    }
}

/// The keys of these rows with their limits.
async fn keys(tx: &mut Tx, rows: Vec<PgRow>) -> Result<Vec<(Key, String)>> {
    let ids: Vec<Uuid> = rows
        .iter()
        .map(|r| r.try_get("id"))
        .collect::<std::result::Result<_, _>>()?;
    let limits = sqlx::query(
        "SELECT agent_id, client_id, level, actions, used_at FROM agent_limits \
         WHERE tenant_id = $1 AND agent_id = ANY($2) ORDER BY client_id",
    )
    .bind(tx.tenant().0)
    .bind(&ids)
    .fetch_all(tx.on())
    .await?;
    let mut all = vec![];
    for row in &rows {
        let id: Uuid = row.try_get("id")?;
        let mut its = vec![];
        for l in &limits {
            if l.try_get::<Uuid, _>("agent_id")? != id {
                continue;
            }
            its.push(Limit {
                program: l.try_get("client_id")?,
                level: match l.try_get("level")? {
                    Some("read") => Some(Level::Read),
                    Some("change") => Some(Level::Change),
                    _ => None,
                },
                actions: l
                    .try_get::<Vec<String>, _>("actions")?
                    .into_iter()
                    .collect(),
                used_at: l.try_get("used_at")?,
            });
        }
        let secret = |name, until| {
            let hash: Option<Vec<u8>> = row.try_get(name)?;
            Ok::<_, Error>(hash.map(|hash| Secret { hash, until }))
        };
        let secrets = [
            secret("secret", None)?,
            secret("old_secret", row.try_get("old_until")?)?,
        ];
        let key = Key::restore(KeyData {
            tenant: tx.tenant(),
            id,
            version: row.try_get("version")?,
            owner: row.try_get("account_id")?,
            name: row.try_get("name")?,
            agent: row.try_get("is_agent")?,
            client: row.try_get("client")?,
            created_at: row.try_get("created_at")?,
            until: row.try_get("until")?,
            secrets: secrets.into_iter().flatten().collect(),
            limits: its,
        });
        all.push((key, row.try_get("owner_name")?));
    }
    Ok(all)
}

async fn write_limits(tx: &mut Tx, k: &KeyData) -> Result<()> {
    let programs: Vec<&String> = k.limits.iter().map(|l| &l.program).collect();
    sqlx::query(
        "DELETE FROM agent_limits WHERE tenant_id = $1 AND agent_id = $2 AND client_id <> ALL($3)",
    )
    .bind(k.tenant.0)
    .bind(k.id)
    .bind(programs)
    .execute(tx.on())
    .await?;
    for l in &k.limits {
        let actions: Vec<&String> = l.actions.iter().collect();
        // One whose program is gone since is left out.
        sqlx::query(
            "INSERT INTO agent_limits (tenant_id, agent_id, client_id, level, actions) \
             SELECT $1, $2, id, $4, $5 FROM clients WHERE tenant_id = $1 AND id = $3 \
             ON CONFLICT (tenant_id, agent_id, client_id) DO UPDATE SET level = $4, actions = $5",
        )
        .bind(k.tenant.0)
        .bind(k.id)
        .bind(&l.program)
        .bind(l.level.map(level_word))
        .bind(actions)
        .execute(tx.on())
        .await?;
    }
    Ok(())
}

async fn insert(tx: &mut Tx, key: &Key) -> Result<()> {
    let k = key.data();
    sqlx::query(
        "INSERT INTO agents (tenant_id, id, version, account_id, name, is_agent, client, created_at, until, \
                             secret) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(k.tenant.0)
    .bind(k.id)
    .bind(k.version)
    .bind(k.owner)
    .bind(&k.name)
    .bind(k.agent)
    .bind(&k.client)
    .bind(k.created_at)
    .bind(k.until)
    .bind(k.secrets.first().map(|s| &s.hash))
    .execute(tx.on())
    .await
    .map_err(same_name)?;
    write_limits(tx, k).await
}

/// Keeps others from changing what hangs below a key at the same moment. False:
/// it is gone.
async fn hold(tx: &mut Tx, key: Uuid) -> Result<bool> {
    let sql = "SELECT FROM agents WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE";
    let row = sqlx::query(sql).bind(tx.tenant().0).bind(key);
    Ok(row.fetch_optional(tx.on()).await?.is_some())
}

/// `parent`: the refresh token that they are given for.
async fn write_tokens(
    tx: &mut Tx,
    (id, parent): (Uuid, Option<&[u8]>),
    pair: &Pair,
    now: Time,
) -> Result<()> {
    let access = (&pair.access.hash, false, Some(pair.access.until));
    for (hash, refreshes, until) in [access, (&pair.refresh, true, None)] {
        sqlx::query(
            "INSERT INTO agent_tokens (tenant_id, token, agent_id, refreshes, parent, made_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(tx.tenant().0)
        .bind(hash)
        .bind(id)
        .bind(refreshes)
        .bind(parent)
        .bind(now)
        .bind(until)
        .execute(tx.on())
        .await?;
    }
    sqlx::query(
        "DELETE FROM agent_tokens WHERE tenant_id = $1 AND token IN \
             (SELECT token FROM agent_tokens WHERE tenant_id = $1 AND agent_id = $2 AND NOT refreshes \
              ORDER BY made_at DESC, token OFFSET $3)",
    )
    .bind(tx.tenant().0)
    .bind(id)
    .bind(ACCESS_AT_ONCE)
    .execute(tx.on())
    .await?;
    Ok(())
}

fn wish(row: &PgRow) -> Result<Wish> {
    Ok(Wish {
        id: row.try_get("id")?,
        key: row.try_get("agent_id")?,
        program: row.try_get("client_id")?,
        action: row.try_get("action")?,
        why: row.try_get("why")?,
        asked_at: row.try_get("asked_at")?,
        refused_at: row.try_get("refused_at")?,
    })
}

#[async_trait]
impl agent::Store for Store {
    async fn of_owner(&self, t: TenantId, owner: Uuid) -> Result<Vec<Key>> {
        let mut tx = self.0.tenant(t).await?;
        let rows = sqlx::query(select("a.account_id = $2 ORDER BY a.id DESC"))
            .bind(t.0)
            .bind(owner)
            .fetch_all(tx.on())
            .await?;
        let all = keys(&mut tx, rows).await?;
        Ok(all.into_iter().map(|(key, _)| key).collect())
    }

    async fn of_program(&self, t: TenantId, program: &str) -> Result<Vec<(Key, String)>> {
        let mut tx = self.0.tenant(t).await?;
        let sql = select(
            "EXISTS (SELECT FROM agent_limits l WHERE l.tenant_id = a.tenant_id AND l.agent_id = a.id \
                     AND l.client_id = $2) ORDER BY lower(o.name), a.id DESC",
        );
        let rows = sqlx::query(sql).bind(t.0).bind(program);
        let rows = rows.fetch_all(tx.on()).await?;
        keys(&mut tx, rows).await
    }

    async fn key(&self, t: TenantId, id: Uuid) -> Result<Option<Key>> {
        let mut tx = self.0.tenant(t).await?;
        let rows = sqlx::query(select("a.id = $2")).bind(t.0).bind(id);
        let rows = rows.fetch_all(tx.on()).await?;
        Ok(keys(&mut tx, rows).await?.pop().map(|(key, _)| key))
    }

    async fn insert(&self, key: &Key, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(key.data().tenant).await?;
        insert(&mut tx, key).await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn save(&self, saved: &Saved<'_>, note: &Note) -> Result<()> {
        let k = saved.key.data();
        let mut tx = self.0.tenant(k.tenant).await?;
        // A connection has none of its own, and nobody has more than two.
        let old = k.secrets.get(1);
        let done = sqlx::query(
            "UPDATE agents SET version = $3, name = $4, until = $5, secret = $6, old_secret = $7, old_until = $8 \
             WHERE tenant_id = $1 AND id = $2 AND version = $3 - 1",
        )
        .bind(k.tenant.0)
        .bind(k.id)
        .bind(k.version)
        .bind(&k.name)
        .bind(k.until)
        .bind(k.secrets.first().map(|s| &s.hash))
        .bind(old.map(|s| &s.hash))
        .bind(old.and_then(|s| s.until))
        .execute(tx.on())
        .await
        .map_err(same_name)?;
        if done.rows_affected() == 0 {
            return Err(changed_meanwhile());
        }
        write_limits(&mut tx, k).await?;
        if let Some(wish) = saved.wish {
            sqlx::query("DELETE FROM agent_wishes WHERE tenant_id = $1 AND id = $2")
                .bind(k.tenant.0)
                .bind(wish)
                .execute(tx.on())
                .await?;
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn end(&self, t: TenantId, id: Uuid, note: &Note) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let done = sqlx::query("DELETE FROM agents WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        tx.note(note).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn holder(&self, t: TenantId, id: Uuid, hash: &[u8], now: Time) -> Result<Option<Key>> {
        let mut tx = self.0.tenant(t).await?;
        let sql = select(
            "a.id = $2 AND o.state = 'active' AND coalesce(a.until > $4, true) \
             AND (a.secret = $3 OR (a.old_secret = $3 AND a.old_until > $4) \
                  OR EXISTS (SELECT FROM agent_tokens k WHERE k.tenant_id = a.tenant_id AND k.agent_id = a.id \
                             AND k.token = $3 AND k.expires_at > $4))",
        );
        let rows = sqlx::query(sql).bind(t.0).bind(id).bind(hash).bind(now);
        let rows = rows.fetch_all(tx.on()).await?;
        Ok(keys(&mut tx, rows).await?.pop().map(|(key, _)| key))
    }

    async fn used(&self, t: TenantId, program: &str, keys: &[Uuid], now: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query(
            "UPDATE agent_limits SET used_at = $4 \
             WHERE tenant_id = $1 AND client_id = $2 AND agent_id = ANY($3)",
        )
        .bind(t.0)
        .bind(program)
        .bind(keys)
        .bind(now)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn keep_request(&self, r: &Request) -> Result<()> {
        let mut tx = self.0.tenant(r.tenant).await?;
        let a = &r.asking;
        sqlx::query(
            "INSERT INTO agent_requests (tenant_id, request, browser, client, redirect, response_type, \
                 challenge, challenge_method, state, scope, resource, app, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(r.tenant.0)
        .bind(&r.hash)
        .bind(&r.browser)
        .bind(&a.client)
        .bind(&a.redirect)
        .bind(&a.response_type)
        .bind(&a.challenge)
        .bind(&a.challenge_method)
        .bind(&a.state)
        .bind(&a.scope)
        .bind(&a.resource)
        .bind(&r.app)
        .bind(r.expires_at)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn request(
        &self,
        t: TenantId,
        hash: &[u8],
        browser: &[u8],
        now: Time,
    ) -> Result<Option<Request>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query(
            "SELECT * FROM agent_requests \
             WHERE tenant_id = $1 AND request = $2 AND browser = $3 AND expires_at > $4",
        )
        .bind(t.0)
        .bind(hash)
        .bind(browser)
        .bind(now)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(Request {
            tenant: t,
            hash: row.try_get("request")?,
            browser: row.try_get("browser")?,
            asking: Asking {
                client: row.try_get("client")?,
                redirect: row.try_get("redirect")?,
                response_type: row.try_get("response_type")?,
                challenge: row.try_get("challenge")?,
                challenge_method: row.try_get("challenge_method")?,
                state: row.try_get("state")?,
                scope: row.try_get("scope")?,
                resource: row.try_get("resource")?,
            },
            app: row.try_get("app")?,
            expires_at: row.try_get("expires_at")?,
        }))
    }

    async fn try_app(&self, r: &Request) -> Result<i32> {
        let mut tx = self.0.tenant(r.tenant).await?;
        let tries: Option<i32> = sqlx::query_scalar(
            "UPDATE agent_requests SET tries = tries + 1 WHERE tenant_id = $1 AND request = $2 RETURNING tries",
        )
        .bind(r.tenant.0)
        .bind(&r.hash)
        .fetch_optional(tx.on())
        .await?;
        tx.commit().await?;
        tries.ok_or_else(answered)
    }

    async fn name_app(&self, r: &Request, name: &str) -> Result<()> {
        let mut tx = self.0.tenant(r.tenant).await?;
        sqlx::query("UPDATE agent_requests SET app = $3 WHERE tenant_id = $1 AND request = $2")
            .bind(r.tenant.0)
            .bind(&r.hash)
            .bind(name)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }

    async fn drop_request(&self, r: &Request) -> Result<bool> {
        let mut tx = self.0.tenant(r.tenant).await?;
        let dropped = drop_request(&mut tx, r).await?;
        tx.commit().await?;
        Ok(dropped)
    }

    async fn connect(&self, r: &Request, key: &Key, code: &Code, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(r.tenant).await?;
        if !drop_request(&mut tx, r).await? {
            return Err(answered());
        }
        insert(&mut tx, key).await?;
        sqlx::query(
            "INSERT INTO agent_codes (tenant_id, code, agent_id, redirect, challenge, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(r.tenant.0)
        .bind(&code.hash)
        .bind(code.key)
        .bind(&code.redirect)
        .bind(&code.challenge)
        .bind(code.expires_at)
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn code(&self, t: TenantId, hash: &[u8]) -> Result<Option<Code>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query(
            "SELECT c.* FROM agent_codes c JOIN agents a ON a.tenant_id = c.tenant_id AND a.id = c.agent_id \
             JOIN accounts o ON o.tenant_id = a.tenant_id AND o.id = a.account_id \
             WHERE c.tenant_id = $1 AND c.code = $2 AND o.state = 'active'",
        )
        .bind(t.0)
        .bind(hash)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(Code {
            tenant: t,
            hash: row.try_get("code")?,
            key: row.try_get("agent_id")?,
            redirect: row.try_get("redirect")?,
            challenge: row.try_get("challenge")?,
            expires_at: row.try_get("expires_at")?,
            used: row.try_get::<Option<Time>, _>("used_at")?.is_some(),
        }))
    }

    async fn redeem(&self, code: &Code, pair: &Pair, now: Time) -> Result<bool> {
        let mut tx = self.0.tenant(code.tenant).await?;
        let done = sqlx::query(
            "UPDATE agent_codes SET used_at = $3 WHERE tenant_id = $1 AND code = $2 AND used_at IS NULL",
        )
        .bind(code.tenant.0)
        .bind(&code.hash)
        .bind(now)
        .execute(tx.on())
        .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        write_tokens(&mut tx, (code.key, None), pair, now).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn refresh(&self, t: TenantId, hash: &[u8]) -> Result<Option<Refresh>> {
        let mut tx = self.0.tenant(t).await?;
        let row: Option<(Uuid, Option<Time>)> = sqlx::query_as(
            "SELECT k.agent_id, k.used_at FROM agent_tokens k \
             JOIN agents a ON a.tenant_id = k.tenant_id AND a.id = k.agent_id \
             JOIN accounts o ON o.tenant_id = a.tenant_id AND o.id = a.account_id \
             WHERE k.tenant_id = $1 AND k.token = $2 AND k.refreshes AND o.state = 'active'",
        )
        .bind(t.0)
        .bind(hash)
        .fetch_optional(tx.on())
        .await?;
        Ok(row.map(|(key, used_at)| Refresh {
            tenant: t,
            hash: hash.to_vec(),
            key,
            used_at,
        }))
    }

    async fn rotate(&self, old: &Refresh, pair: &Pair, now: Time) -> Result<Rotated> {
        let mut tx = self.0.tenant(old.tenant).await?;
        // Two that came from the same token are used one after the other.
        if !hold(&mut tx, old.key).await? {
            return Ok(Rotated::Gone);
        }
        let used: Option<(bool, i64)> = sqlx::query_as(
            "UPDATE agent_tokens k SET used_at = coalesce(used_at, $4) \
             WHERE tenant_id = $1 AND agent_id = $2 AND token = $3 AND refreshes RETURNING \
                 EXISTS (SELECT FROM agent_tokens o WHERE o.tenant_id = $1 AND o.parent = k.parent \
                         AND o.token <> k.token AND o.used_at IS NOT NULL), \
                 (SELECT count(*) FROM agent_tokens o WHERE o.tenant_id = $1 AND o.agent_id = $2 \
                  AND o.refreshes AND o.made_at > $5)",
        )
        .bind(old.tenant.0)
        .bind(old.key)
        .bind(&old.hash)
        .bind(now)
        .bind(now - Duration::HOUR)
        .fetch_optional(tx.on())
        .await?;
        match used {
            None => return Ok(Rotated::Gone),
            Some((true, _)) => return Ok(Rotated::Twice),
            Some((_, made)) if made >= REFRESHES_AN_HOUR => return Ok(Rotated::TooMany),
            _ => {}
        }
        write_tokens(&mut tx, (old.key, Some(&old.hash)), pair, now).await?;
        tx.commit().await?;
        Ok(Rotated::Done)
    }

    async fn wishes(&self, t: TenantId, owner: Uuid) -> Result<Vec<Wish>> {
        let mut tx = self.0.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT w.* FROM agent_wishes w JOIN agents a ON a.tenant_id = w.tenant_id AND a.id = w.agent_id \
             WHERE w.tenant_id = $1 AND a.account_id = $2 AND w.refused_at IS NULL ORDER BY w.asked_at, w.id",
        )
        .bind(t.0)
        .bind(owner)
        .fetch_all(tx.on())
        .await?;
        rows.iter().map(wish).collect()
    }

    async fn wishes_of(&self, t: TenantId, key: Uuid) -> Result<Vec<Wish>> {
        let mut tx = self.0.tenant(t).await?;
        let sql = "SELECT * FROM agent_wishes WHERE tenant_id = $1 AND agent_id = $2";
        let rows = sqlx::query(sql).bind(t.0).bind(key);
        rows.fetch_all(tx.on()).await?.iter().map(wish).collect()
    }

    async fn count_wish(&self, t: TenantId, key: Uuid, now: Time) -> Result<i32> {
        let mut tx = self.0.tenant(t).await?;
        let asked: Option<i32> = sqlx::query_scalar(
            "UPDATE agents SET asked = CASE WHEN asked_from > $4 THEN asked + 1 ELSE 1 END, \
                 asked_from = CASE WHEN asked_from > $4 THEN asked_from ELSE $3 END \
             WHERE tenant_id = $1 AND id = $2 RETURNING asked",
        )
        .bind(t.0)
        .bind(key)
        .bind(now)
        .bind(now - Duration::HOUR)
        .fetch_optional(tx.on())
        .await?;
        tx.commit().await?;
        asked.ok_or_else(key_gone)
    }

    async fn add_wish(&self, t: TenantId, w: &Wish, note: &Note) -> Result<Added> {
        let mut tx = self.0.tenant(t).await?;
        if !hold(&mut tx, w.key).await? {
            return Err(key_gone());
        }
        let open = "SELECT count(*) FROM agent_wishes \
                    WHERE tenant_id = $1 AND agent_id = $2 AND refused_at IS NULL";
        let open = sqlx::query_scalar(open).bind(t.0).bind(w.key);
        let open: i64 = open.fetch_one(tx.on()).await?;
        // One that was refused long ago makes room for the new one.
        let done = sqlx::query(
            "INSERT INTO agent_wishes (tenant_id, id, agent_id, client_id, action, why, asked_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (tenant_id, agent_id, client_id, action) \
             DO UPDATE SET id = $2, why = $6, asked_at = $7, refused_at = NULL WHERE agent_wishes.refused_at <= $8",
        )
        .bind(t.0)
        .bind(w.id)
        .bind(w.key)
        .bind(&w.program)
        .bind(&w.action)
        .bind(&w.why)
        .bind(w.asked_at)
        .bind(w.asked_at - NO_LENGTH)
        .execute(tx.on())
        .await?;
        if done.rows_affected() == 0 {
            return Ok(Added::Known);
        }
        if open >= MAX_OPEN {
            return Ok(Added::TooMany);
        }
        tx.note(note).await?;
        tx.commit().await?;
        Ok(match open {
            0 => Added::First,
            _ => Added::More,
        })
    }

    async fn refuse_wish(&self, t: TenantId, id: Uuid, now: Time, note: &Note) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let done = sqlx::query(
            "UPDATE agent_wishes SET refused_at = $3 \
             WHERE tenant_id = $1 AND id = $2 AND refused_at IS NULL",
        )
        .bind(t.0)
        .bind(id)
        .bind(now)
        .execute(tx.on())
        .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        tx.note(note).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn tidy(&self, t: TenantId, now: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        for (sql, before) in [
            (
                "DELETE FROM agents WHERE tenant_id = $1 AND until <= $2",
                now - SEEN,
            ),
            (
                "DELETE FROM agents a WHERE tenant_id = $1 AND client IS NOT NULL AND created_at <= $2 \
                 AND NOT EXISTS (SELECT FROM agent_tokens k WHERE k.tenant_id = a.tenant_id AND k.agent_id = a.id)",
                now - NEVER_CAME,
            ),
            (
                "DELETE FROM agent_requests WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM agent_codes WHERE tenant_id = $1 AND expires_at <= $2",
                now - CODE_KEPT,
            ),
            (
                "DELETE FROM agent_tokens WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            // With those that were given for the same token and never used: nobody
            // would notice any more that two go on.
            (
                "DELETE FROM agent_tokens k WHERE tenant_id = $1 AND refreshes AND (used_at <= $2 OR EXISTS \
                     (SELECT FROM agent_tokens o WHERE o.tenant_id = $1 AND o.parent = k.parent AND o.used_at <= $2))",
                now - REMEMBERED,
            ),
            (
                "DELETE FROM agent_wishes WHERE tenant_id = $1 AND refused_at <= $2",
                now - NO_LENGTH,
            ),
            (
                "DELETE FROM agent_wishes WHERE tenant_id = $1 AND refused_at IS NULL AND asked_at <= $2",
                now - FORGOTTEN,
            ),
        ] {
            let query = sqlx::query(sql).bind(t.0).bind(before);
            query.execute(tx.on()).await?;
        }
        tx.commit().await
    }
}

async fn drop_request(tx: &mut Tx, r: &Request) -> Result<bool> {
    let done = sqlx::query("DELETE FROM agent_requests WHERE tenant_id = $1 AND request = $2")
        .bind(r.tenant.0)
        .bind(&r.hash)
        .execute(tx.on())
        .await?;
    Ok(done.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use idp_core::agent::{
        About, Access, Action, Document, Documents, Failure, News, Owner, Place, Post, Programs,
        Redeeming, Secrets, Service, Store as _, Tokens, Wanted,
    };
    use idp_core::kernel::{Actor, Origin};

    use super::*;
    use crate::db::testdb;
    use crate::now;
    use crate::secrets::Argon;

    const APP: &str = "https://app.example/client.json";
    const BACK: &str = "http://localhost:4711/back";
    const VERIFIER: &str = "a verifier that is long enough for everybody";

    /// One program where one thing can be done that is not the owner's.
    struct World {
        db: Db,
        store: Arc<Store>,
        service: Service,
        news: Arc<Mutex<Vec<News>>>,
        t: TenantId,
        ada: Uuid,
    }

    struct Notes;

    #[async_trait]
    impl Programs for Notes {
        async fn places(&self, _: TenantId, _: Uuid) -> Result<Vec<Place>> {
            let action = |name: &str, level, mine| Action {
                name: name.into(),
                title: name.into(),
                level,
                for_keys: name != "people.manage",
                mine,
                roles: vec![],
            };
            let many = (0..25).map(|n| action(&format!("many.n{n}"), Some(Level::Change), true));
            let its = [
                action("page.read", Some(Level::Read), true),
                action("page.edit", Some(Level::Change), true),
                action("page.burn", Some(Level::Change), false),
                action("people.manage", None, true),
            ];
            Ok(vec![Place {
                id: "notes".into(),
                name: "Field Notes".into(),
                origins: ["https://notes.example".to_owned()].into(),
                actions: its.into_iter().chain(many).collect(),
                ..Place::default()
            }])
        }
    }

    #[async_trait]
    impl Documents for Notes {
        async fn fetch(&self, address: &str) -> Result<Document> {
            Ok(Document {
                client_id: address.to_owned(),
                name: Some("Claude".into()),
                redirects: vec!["http://localhost/back".into()],
                auth_method: Some("none".into()),
            })
        }
    }

    struct Kept(Arc<Mutex<Vec<News>>>);

    #[async_trait]
    impl Post for Kept {
        async fn tell(&self, _: TenantId, _: Uuid, news: News) {
            self.0.lock().unwrap().push(news);
        }
    }

    async fn run(db: &Db, t: TenantId, sql: &'static str, ids: &[Uuid]) {
        let mut tx = db.tenant(t).await.unwrap();
        let query = ids
            .iter()
            .fold(sqlx::query(sql).bind(t.0), |q, id| q.bind(*id));
        query.execute(tx.on()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn one<T>(db: &Db, t: TenantId, sql: &'static str) -> T
    where
        T: Send + Unpin + sqlx::Type<sqlx::Postgres> + for<'a> sqlx::Decode<'a, sqlx::Postgres>,
    {
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
    }

    impl World {
        async fn new(db: Db) -> World {
            let t = testdb::tenant(&db, "a").await;
            let ada = World::people(&db, t).await;
            let news = Arc::default();
            let store = Arc::new(Store(db.clone()));
            let service = Service {
                store: store.clone(),
                programs: Arc::new(Notes),
                documents: Arc::new(Notes),
                secrets: Arc::new(Argon::default()),
                post: Arc::new(Kept(Arc::clone(&news))),
                plain_http: false,
                now,
                new_id: Uuid::now_v7,
            };
            World {
                db,
                store,
                service,
                news,
                t,
                ada,
            }
        }

        /// Ada and the program, in a tenant.
        async fn people(db: &Db, t: TenantId) -> Uuid {
            let ada = Uuid::now_v7();
            for sql in [
                "INSERT INTO accounts (tenant_id, id, version, name, state, is_admin, created_at) \
                 VALUES ($1, $2, 1, 'Ada', 'active', false, now())",
                "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                      algorithm, proof, pkce_optional, created_at, icon) \
                 SELECT $1, 'notes', 1, 'Notes', '{}', '{}', true, 'ES256', 'secret', false, now(), '' \
                 WHERE $2 IS NOT NULL",
            ] {
                run(db, t, sql, &[ada]).await;
            }
            ada
        }

        fn origin(&self) -> Origin {
            Origin::person(self.ada, "::1")
        }

        fn owner<'a>(&self, origin: &'a Origin, proved: bool) -> Owner<'a> {
            Owner {
                actor: Actor {
                    tenant: self.t,
                    id: self.ada,
                },
                origin,
                proved,
            }
        }

        async fn number(&self, sql: &'static str) -> i64 {
            one(&self.db, self.t, sql).await
        }

        fn told(&self) -> Vec<News> {
            std::mem::take(&mut self.news.lock().unwrap())
        }

        /// The app sends its person, who says yes; the code comes back.
        async fn connect(&self, name: &str) -> String {
            let origin = self.origin();
            let owner = self.owner(&origin, true);
            let asked = self.service.begin(self.t, "browser", asking()).await;
            let reference = asked.unwrap().unwrap();
            let look = self.service.look(&owner, "browser", &reference).await;
            let look = look.unwrap();
            assert_eq!((look.app.as_str(), look.on_this_computer), ("Claude", true));
            let from = ("browser", reference.as_str(), "https://id.example/agents");
            let to = self.service.connect(&owner, from, wanted(name)).await;
            let to = url::Url::parse(&to.unwrap()).unwrap();
            let of = |name: &str| {
                let mut all = to.query_pairs();
                let found = all.find(|(n, _)| n == name).unwrap();
                found.1.into_owned()
            };
            assert_eq!(of("state"), "s");
            assert_eq!(of("iss"), "https://id.example/agents");
            of("code")
        }

        async fn redeem(&self, code: &str) -> std::result::Result<Tokens, Failure> {
            let r = Redeeming {
                client: APP,
                code,
                redirect: Some(BACK),
                verifier: VERIFIER,
                resource: Some("https://notes.example/mcp"),
            };
            self.service.redeem(self.t, "::1", r).await
        }

        async fn refresh(&self, token: &str) -> std::result::Result<Tokens, Failure> {
            self.service
                .refresh(self.t, "::1", (APP, token, None))
                .await
        }

        async fn holds(&self, token: &str) -> bool {
            self.service.holder(self.t, token).await.unwrap().is_some()
        }
    }

    fn asking() -> Asking {
        Asking {
            client: APP.into(),
            redirect: BACK.into(),
            response_type: "code".into(),
            challenge: Secrets::challenge(&Argon::default(), VERIFIER),
            challenge_method: "S256".into(),
            state: Some("s".into()),
            scope: "read offline_access".into(),
            resource: "https://notes.example/mcp".into(),
        }
    }

    fn wanted(name: &str) -> Wanted {
        Wanted {
            name: name.into(),
            // The same one whenever it is asked for.
            until: Some(
                (now() + Duration::days(90)).replace_time(sqlx::types::time::Time::MIDNIGHT),
            ),
            limits: vec![Limit::of("notes", Level::Read)],
        }
    }

    fn kind<T>(r: Result<T>) -> Option<Kind> {
        r.err().and_then(|e| e.kind())
    }

    fn word<T>(r: std::result::Result<T, Failure>) -> &'static str {
        match r {
            Ok(_) => "ok",
            Err(Failure::Trouble(t)) => t.code,
            Err(Failure::Fault(e)) => panic!("{e}"),
        }
    }

    /// Story 1, T32.
    #[tokio::test]
    async fn a_key() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (s, origin) = (&w.service, w.origin());
            let (me, not_proved) = (w.owner(&origin, true), w.owner(&origin, false));
            assert_eq!(
                kind(s.make(&not_proved, true, wanted("claude")).await),
                Some(Kind::Unproven)
            );
            let first = s.make(&me, true, wanted("claude")).await.unwrap();
            assert!(first.starts_with("idpk_"));
            assert_eq!(
                kind(s.make(&me, true, wanted("Claude")).await),
                Some(Kind::Exists)
            );
            let key = s.holder(w.t, &first).await.unwrap().unwrap();
            assert_eq!(
                s.overview(&me).await.unwrap().keys,
                std::slice::from_ref(&key)
            );
            let k = key.data();
            assert_eq!(w.store.key(w.t, k.id).await.unwrap().as_ref(), Some(&key));

            // Less needs no proof, more does.
            let mut other = wanted("claude");
            other.limits[0].level = Some(Level::Change);
            let changed = s.change(&not_proved, (k.id, 1), other.clone()).await;
            assert_eq!(kind(changed), Some(Kind::Unproven));
            s.change(&me, (k.id, 1), other).await.unwrap();
            assert_eq!(
                kind(s.change(&me, (k.id, 1), wanted("claude")).await),
                Some(Kind::Conflict)
            );
            s.change(&not_proved, (k.id, 2), wanted("notes agent"))
                .await
                .unwrap();
            let news = [News::Made("claude".into()), News::Widened("claude".into())];
            assert_eq!(w.told(), news);

            // The secret before works for another day, or no more; a mail either way (T58).
            let second = s.renew(&me, (k.id, 3), true).await.unwrap();
            assert_eq!(w.told(), [News::NewSecret("notes agent".into())]);
            assert!(w.holds(&first).await && w.holds(&second).await);
            run(
                &w.db,
                w.t,
                "UPDATE agents SET old_until = now() WHERE tenant_id = $1",
                &[],
            )
            .await;
            assert!(!w.holds(&first).await && w.holds(&second).await);
            let third = s.renew(&me, (k.id, 4), false).await.unwrap();
            assert!(!w.holds(&second).await && w.holds(&third).await);

            s.used(w.t, "notes", &[k.id, Uuid::now_v7()]).await.unwrap();
            let used = s.overview(&me).await.unwrap().keys[0].data().limits[0].used_at;
            assert!(used.is_some());
            let there = w.store.of_program(w.t, "notes").await.unwrap();
            assert_eq!((there.len(), there[0].1.as_str()), (1, "Ada"));

            // It rests while the account is closed, and is over at its end.
            let state = |sql| run(&w.db, w.t, sql, &[]);
            state("UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1").await;
            assert!(!w.holds(&third).await);
            state("UPDATE accounts SET state = 'active' WHERE tenant_id = $1").await;
            assert!(w.holds(&third).await);
            state("UPDATE agents SET until = now() WHERE tenant_id = $1").await;
            assert!(!w.holds(&third).await);

            s.end(&not_proved, k.id).await.unwrap();
            assert_eq!(kind(s.end(&not_proved, k.id).await), Some(Kind::NotFound));
            let log = "SELECT string_agg(action, ' ' ORDER BY number) FROM audit";
            let log: String = one(&w.db, w.t, log).await;
            assert_eq!(
                log,
                "agent.make agent.change agent.change agent.new_secret agent.new_secret agent.end"
            );
            assert_eq!(w.number("SELECT count(*) FROM agent_limits").await, 0);
        })
        .await;
    }

    /// FR-501: what its owner made for an agent may go on without an end, an app may not.
    #[tokio::test]
    async fn a_key_without_end() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (s, origin) = (&w.service, w.origin());
            let me = w.owner(&origin, true);
            let endless = Wanted {
                until: None,
                ..wanted("claude")
            };
            let key = s.make(&me, true, endless.clone()).await.unwrap();
            let k = s.holder(w.t, &key).await.unwrap().unwrap();
            assert_eq!((k.data().agent, k.data().until), (true, None));
            // One that has an end can lose it, and get it back.
            s.change(&me, (k.data().id, 1), wanted("claude"))
                .await
                .unwrap();
            s.change(&me, (k.data().id, 2), endless).await.unwrap();
            assert!(w.holds(&key).await);

            w.connect("Claude app").await;
            let forever =
                "UPDATE agents SET until = NULL WHERE tenant_id = $1 AND client IS NOT NULL";
            let mut tx = w.db.tenant(w.t).await.unwrap();
            let done = sqlx::query(forever).bind(w.t.0).execute(tx.on()).await;
            assert!(done.is_err());
        })
        .await;
    }

    /// Story 2, FR-504.
    #[tokio::test]
    async fn a_connection() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let code = w.connect("Claude").await;
            assert_eq!(
                w.told(),
                [News::Connected("Claude".into(), "app.example".into())]
            );
            let bad = Redeeming {
                client: APP,
                code: &code,
                redirect: None,
                verifier: "another verifier",
                resource: None,
            };
            assert_eq!(
                word(w.service.redeem(w.t, "::1", bad).await),
                "invalid_grant"
            );
            let first = w.redeem(&code).await.unwrap();
            assert_eq!(first.scope, ["read"]);
            assert!(w.holds(&first.access).await);
            assert!(
                !w.holds(&first.refresh).await,
                "that is for one address only"
            );

            // An answer got lost: the same one again, a moment later.
            let second = w.refresh(&first.refresh).await.unwrap();
            let third = w.refresh(&first.refresh).await.unwrap();
            assert!(w.holds(&first.access).await && w.holds(&third.access).await);
            // Much later it is a thief, or the app after one.
            let long_ago =
                "UPDATE agent_tokens SET used_at = used_at - interval '31 s' WHERE tenant_id = $1";
            run(&w.db, w.t, long_ago, &[]).await;
            w.refresh(&second.refresh).await.unwrap();
            assert_eq!(word(w.refresh(&first.refresh).await), "invalid_grant");
            assert!(!w.holds(&third.access).await);
            assert_eq!(w.told(), [News::CutOff("Claude".into())]);
            assert_eq!(w.number("SELECT count(*) FROM agents").await, 0);

            // The same for a code.
            let code = w.connect("Claude").await;
            let tokens = w.redeem(&code).await.unwrap();
            assert_eq!(word(w.redeem(&code).await), "invalid_grant");
            assert!(!w.holds(&tokens.access).await);

            // While the account is closed there is nothing new, and it goes on after.
            let code = w.connect("Claude").await;
            let tokens = w.redeem(&code).await.unwrap();
            let state = |sql| run(&w.db, w.t, sql, &[]);
            state("UPDATE accounts SET state = 'suspended' WHERE tenant_id = $1").await;
            assert_eq!(word(w.refresh(&tokens.refresh).await), "invalid_grant");
            state("UPDATE accounts SET state = 'active' WHERE tenant_id = $1").await;
            let tokens = w.refresh(&tokens.refresh).await.unwrap();
            // An app that runs wild stops for a while, and loses nothing by it (T57).
            for _ in 2..REFRESHES_AN_HOUR {
                w.refresh(&tokens.refresh).await.unwrap();
            }
            let access = "SELECT count(*) FROM agent_tokens WHERE NOT refreshes";
            assert_eq!(w.number(access).await, ACCESS_AT_ONCE);
            assert_eq!(word(w.refresh(&tokens.refresh).await), "slow_down");
            state(
                "UPDATE agent_tokens SET made_at = made_at - interval '1 h' WHERE tenant_id = $1",
            )
            .await;
            let tokens = w.refresh(&tokens.refresh).await.unwrap();

            // The app says that it is done.
            w.service.revoke(w.t, "::1", "idpr_nothing").await.unwrap();
            w.service.revoke(w.t, "::1", &tokens.refresh).await.unwrap();
            assert_eq!(w.number("SELECT count(*) FROM agents").await, 0);
        })
        .await;
    }

    /// T57: stolen while the app uses it, within the time in which it may come
    /// twice.
    #[tokio::test]
    async fn two_with_one_connection() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            for at_once in [false, true] {
                let code = w.connect("Claude").await;
                let first = w.redeem(&code).await.unwrap();
                let app = w.refresh(&first.refresh).await.unwrap();
                let thief = w.refresh(&first.refresh).await.unwrap();
                w.told();
                let answers = if at_once {
                    let both = [w.refresh(&thief.refresh), w.refresh(&app.refresh)];
                    futures_util::future::join_all(both).await
                } else {
                    let thief = w.refresh(&thief.refresh).await.unwrap();
                    let next = w.refresh(&thief.refresh).await.unwrap();
                    assert!(w.holds(&next.access).await, "as if an answer got lost");
                    vec![Ok(thief), w.refresh(&app.refresh).await]
                };
                let good = answers.iter().filter(|a| a.is_ok()).count();
                assert_eq!(good, 1);
                assert_eq!(w.told(), [News::CutOff("Claude".into())]);
                for tokens in answers.iter().flatten().chain([&app, &thief]) {
                    assert!(!w.holds(&tokens.access).await);
                }
                assert_eq!(w.number("SELECT count(*) FROM agents").await, 0);
            }
        })
        .await;
    }

    /// T13, T14: who answers, and once.
    #[tokio::test]
    async fn a_question_of_an_app() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (s, origin) = (&w.service, w.origin());
            let (me, not_proved) = (w.owner(&origin, true), w.owner(&origin, false));
            let begin = async |a: Asking| s.begin(w.t, "browser", a).await.unwrap();
            assert_eq!(begin(Asking::default()).await, None);
            let long = Asking {
                state: Some("x".repeat(9000)),
                ..asking()
            };
            assert_eq!(begin(long).await, None);

            let asked = begin(asking()).await.unwrap();
            assert_eq!(
                kind(s.look(&me, "another", &asked).await),
                Some(Kind::NotFound)
            );
            let from = ("browser", asked.as_str(), "iss");
            let blind = s.connect(&me, from, wanted("x")).await;
            assert_eq!(
                kind(blind),
                Some(Kind::Precondition),
                "nobody has read the document"
            );
            assert_eq!(kind(s.refuse(&me, from).await), Some(Kind::Precondition));
            s.look(&me, "browser", &asked).await.unwrap();
            assert_eq!(
                kind(s.connect(&not_proved, from, wanted("x")).await),
                Some(Kind::Unproven)
            );
            let to = s.refuse(&not_proved, from).await.unwrap();
            assert_eq!(to, format!("{BACK}?error=access_denied&state=s&iss=iss"));
            assert_eq!(
                kind(s.look(&me, "browser", &asked).await),
                Some(Kind::NotFound)
            );

            for (change, code) in [
                (
                    Asking {
                        resource: "https://wiki.example".into(),
                        ..asking()
                    },
                    "invalid_target",
                ),
                (
                    Asking {
                        challenge_method: "plain".into(),
                        ..asking()
                    },
                    "invalid_request",
                ),
                (
                    Asking {
                        response_type: "token".into(),
                        ..asking()
                    },
                    "unsupported_response_type",
                ),
            ] {
                let asked = begin(change).await.unwrap();
                let look = s.look(&me, "browser", &asked).await.unwrap();
                assert_eq!(look.place.unwrap_err().code, code);
                let from = ("browser", asked.as_str(), "iss");
                assert_eq!(
                    kind(s.connect(&me, from, wanted("x")).await),
                    Some(Kind::Precondition)
                );
                let to = s.refuse(&me, from).await.unwrap();
                assert!(to.contains(&format!("?error={code}&")), "{to}");
            }

            // The app asked for one program, and gets no other one (T59).
            let asked = begin(asking()).await.unwrap();
            s.look(&me, "browser", &asked).await.unwrap();
            let from = ("browser", asked.as_str(), "iss");
            for others in [&["wiki"][..], &["notes", "wiki"]] {
                let mut more = wanted("x");
                more.limits = others.iter().map(|p| Limit::of(p, Level::Read)).collect();
                assert_eq!(
                    kind(s.connect(&me, from, more).await),
                    Some(Kind::Invalid),
                    "{others:?}"
                );
            }

            // The answer goes nowhere if the document does not know the address.
            let elsewhere = Asking {
                redirect: "https://evil.example/back".into(),
                ..asking()
            };
            let asked = begin(elsewhere).await.unwrap();
            let tries = "SELECT max(tries)::bigint FROM agent_requests";
            for _ in 0..5 {
                let look = s.look(&me, "browser", &asked).await;
                assert!(
                    look.unwrap_err()
                        .to_string()
                        .contains("does not name the address")
                );
            }
            // It is not fetched for ever (T48).
            let look = s.look(&me, "browser", &asked).await;
            assert!(
                look.unwrap_err()
                    .to_string()
                    .contains("begin again in the app")
            );
            assert_eq!(w.number(tries).await, 6);
        })
        .await;
    }

    /// Story 4, T32: a wish changes nothing, and nobody is asked for ever.
    #[tokio::test]
    async fn wishes() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (s, origin) = (&w.service, w.origin());
            let (me, not_proved) = (w.owner(&origin, true), w.owner(&origin, false));
            let token = s.make(&me, true, wanted("claude")).await.unwrap();
            w.told();
            let wish = async |program: &str, action: &str| {
                let key = s.holder(w.t, &token).await.unwrap().unwrap();
                kind(
                    s.wish(&key, "::1", (About::Id(program), action, " to help "))
                        .await,
                )
            };
            assert_eq!(wish("notes", "page.read").await, Some(Kind::Exists));
            assert_eq!(wish("notes", "page.print").await, Some(Kind::NotFound));
            assert_eq!(wish("wiki", "page.read").await, Some(Kind::NotFound));
            assert_eq!(wish("notes", "people.manage").await, Some(Kind::Forbidden));
            for action in ["page.edit", "page.edit", "page.burn"] {
                assert_eq!(wish("notes", action).await, None);
            }
            assert_eq!(
                w.told(),
                [News::Wishes("claude".into())],
                "one mail for all"
            );

            let all = s.overview(&me).await.unwrap().wishes;
            assert_eq!((all.len(), all[0].why.as_str()), (2, "to help"));
            let (edit, burn) = (all[0].id, all[1].id);
            assert_eq!(kind(s.grant(&not_proved, edit).await), Some(Kind::Unproven));
            s.grant(&me, edit).await.unwrap();
            assert_eq!(wish("notes", "page.edit").await, Some(Kind::Exists));
            assert_eq!(
                kind(s.grant(&me, burn).await),
                Some(Kind::Invalid),
                "not Ada's either"
            );
            s.refuse_wish(&not_proved, burn).await.unwrap();
            assert_eq!(wish("notes", "page.burn").await, Some(Kind::Forbidden));
            let long_ago =
                "UPDATE agent_wishes SET refused_at = now() - interval '31 d' WHERE tenant_id = $1";
            run(&w.db, w.t, long_ago, &[]).await;
            assert_eq!(wish("notes", "page.burn").await, None, "a month later");
            assert!(
                s.overview(&me).await.unwrap().wishes[0]
                    .refused_at
                    .is_none()
            );
        })
        .await;
    }

    /// T32, M18: many at the same moment are one mail, and twenty at most.
    #[tokio::test]
    async fn many_wishes_at_once() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (s, origin) = (&w.service, w.origin());
            let me = w.owner(&origin, true);
            let token = s.make(&me, true, wanted("claude")).await.unwrap();
            let key = s.holder(w.t, &token).await.unwrap().unwrap();
            w.told();
            let wish = async |n: usize| {
                let action = format!("many.n{n}");
                kind(
                    s.wish(&key, "::1", (About::Id("notes"), &action, "why"))
                        .await,
                )
            };
            let all = futures_util::future::join_all((0..25).map(wish)).await;
            let too_many = all.iter().filter(|k| **k == Some(Kind::Exhausted));
            assert_eq!(too_many.count(), 5);
            assert_eq!(s.overview(&me).await.unwrap().wishes.len(), 20);
            assert_eq!(w.told(), [News::Wishes("claude".into())]);

            // Thirty in an hour, whatever the answer is.
            let mut known = None;
            for _ in 25..30 {
                known = known.or(kind(
                    s.wish(&key, "::1", (About::Id("notes"), "page.read", "why"))
                        .await,
                ));
            }
            assert_eq!(known, Some(Kind::Exists));
            let more = async || {
                kind(
                    s.wish(&key, "::1", (About::Id("notes"), "page.read", "why"))
                        .await,
                )
            };
            assert_eq!(more().await, Some(Kind::Exhausted));
            let later =
                "UPDATE agents SET asked_from = asked_from - interval '1 h' WHERE tenant_id = $1";
            run(&w.db, w.t, later, &[]).await;
            assert_eq!(more().await, Some(Kind::Exists));
        })
        .await;
    }

    /// T59: a connection stays with its program, whoever asks.
    #[tokio::test]
    async fn a_connection_has_one_program() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (s, origin) = (&w.service, w.origin());
            let me = w.owner(&origin, true);
            let code = w.connect("Claude").await;
            let tokens = w.redeem(&code).await.unwrap();
            let key = s.holder(w.t, &tokens.access).await.unwrap().unwrap();
            let wish = async |program| s.wish(&key, "::1", (program, "page.edit", "why")).await;
            assert_eq!(kind(wish(About::Id("wiki")).await), Some(Kind::Forbidden));
            wish(About::Id("notes")).await.unwrap();
            // The same program by where it lies (RFC 9728).
            wish(About::Address("https://notes.example/mcp"))
                .await
                .unwrap();
            assert_eq!(s.overview(&me).await.unwrap().wishes.len(), 1);
            let nowhere = About::Address("https://wiki.example/mcp");
            assert_eq!(kind(wish(nowhere).await), Some(Kind::NotFound));
            let mut more = wanted("Claude");
            more.limits.push(Limit::of("wiki", Level::Read));
            let changed = s.change(&me, (key.data().id, 1), more).await;
            assert_eq!(kind(changed), Some(Kind::Forbidden));
        })
        .await;
    }

    /// What is over goes by itself.
    #[tokio::test]
    async fn tidies_up() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let origin = w.origin();
            let me = w.owner(&origin, true);
            w.service.make(&me, true, wanted("claude")).await.unwrap();
            w.connect("never came").await;
            let code = w.connect("the app").await;
            // One answer got lost, so one refresh token is never used.
            let first = w.redeem(&code).await.unwrap();
            let second = w.refresh(&first.refresh).await.unwrap();
            w.refresh(&first.refresh).await.unwrap();
            w.refresh(&second.refresh).await.unwrap();
            w.service.begin(w.t, "browser", asking()).await.unwrap();
            let left = "SELECT count(*) || ' ' || (SELECT count(*) FROM agent_requests) || ' ' || \
                               (SELECT count(*) FROM agent_codes) || ' ' || (SELECT count(*) FROM agent_tokens) \
                        FROM agents";
            let left = async |after: Duration| {
                w.store.tidy(w.t, now() + after).await.unwrap();
                one::<String>(&w.db, w.t, left).await
            };
            assert_eq!(left(Duration::ZERO).await, "3 1 2 8");
            assert_eq!(left(Duration::hours(2)).await, "2 0 1 4");
            assert_eq!(left(Duration::days(89)).await, "2 0 0 4");
            // The two that were used, and the one beside them.
            assert_eq!(left(Duration::days(91)).await, "2 0 0 1");
            assert_eq!(left(Duration::days(118)).await, "2 0 0 1", "it ended, and can be seen");
            assert_eq!(left(Duration::days(121)).await, "0 0 0 0");
        })
        .await;
    }

    /// T24. Every method of the port has to be here.
    #[tokio::test]
    async fn no_method_reaches_into_another_tenant() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let b = testdb::tenant(&w.db, "b").await;
            World::people(&w.db, b).await;
            let (s, origin) = (&w.store, w.origin());
            let (me, note) = (
                w.owner(&origin, true),
                origin.note(now(), "test", "account", w.ada),
            );
            let token = w.service.make(&me, true, wanted("claude")).await.unwrap();
            let key = w.service.holder(w.t, &token).await.unwrap().unwrap();
            w.service
                .wish(&key, "::1", (About::Id("notes"), "page.edit", "why"))
                .await
                .unwrap();
            let hash = |text: &str| Secrets::hash(&Argon::default(), text);
            let code = w.connect("the app").await;
            let tokens = w.redeem(&code).await.unwrap();
            let asked = w
                .service
                .begin(w.t, "browser", asking())
                .await
                .unwrap()
                .unwrap();
            let request = w
                .store
                .request(w.t, &hash(&asked), &hash("browser"), now())
                .await;
            let request = request.unwrap().unwrap();
            let of_a = "SELECT (SELECT string_agg(a::text, ' ') FROM agents a) \
                 || (SELECT string_agg(l::text, ' ') FROM agent_limits l) \
                 || (SELECT string_agg(r::text, ' ') FROM agent_requests r) \
                 || (SELECT string_agg(c::text, ' ') FROM agent_codes c) \
                 || (SELECT string_agg(k::text, ' ') FROM agent_tokens k) \
                 || (SELECT string_agg(w::text, ' ') FROM agent_wishes w)";
            let before: String = one(&w.db, w.t, of_a).await;

            let id = key.data().id;
            let in_b = Request {
                tenant: b,
                app: Some("stolen".into()),
                ..request.clone()
            };
            let theirs = |change: &dyn Fn(&mut KeyData)| {
                let mut data = key.data().clone();
                data.tenant = b;
                change(&mut data);
                Key::restore(data)
            };
            let new = Code {
                tenant: b,
                hash: hash(&code),
                key: Uuid::now_v7(),
                redirect: BACK.into(),
                challenge: String::new(),
                expires_at: now(),
                used: false,
            };
            let pair = Pair {
                access: Access {
                    hash: vec![1],
                    until: now() + Duration::HOUR,
                },
                refresh: vec![2],
            };
            let mut done = BTreeSet::new();
            let mut tried = |method: &'static str| assert!(done.insert(method));

            tried("of_owner");
            assert!(s.of_owner(b, w.ada).await.unwrap().is_empty());
            tried("of_program");
            assert!(s.of_program(b, "notes").await.unwrap().is_empty());
            tried("key");
            assert!(s.key(b, id).await.unwrap().is_none());
            tried("insert");
            assert!(
                s.insert(&theirs(&|_| ()), &note).await.is_err(),
                "Ada is not in b"
            );
            tried("save");
            let other = theirs(&|k| k.version += 1);
            let saved = Saved {
                key: &other,
                wish: None,
            };
            assert_eq!(kind(s.save(&saved, &note).await), Some(Kind::Conflict));
            tried("end");
            assert!(!s.end(b, id, &note).await.unwrap());
            tried("holder");
            assert!(
                s.holder(b, id, &hash(&token), now())
                    .await
                    .unwrap()
                    .is_none()
            );
            tried("used");
            s.used(b, "notes", &[id], now()).await.unwrap();
            tried("request");
            let found = s.request(b, &request.hash, &request.browser, now()).await;
            assert!(found.unwrap().is_none());
            tried("try_app");
            assert_eq!(kind(s.try_app(&in_b).await), Some(Kind::Conflict));
            tried("name_app");
            s.name_app(&in_b, "stolen").await.unwrap();
            tried("drop_request");
            assert!(!s.drop_request(&in_b).await.unwrap());
            tried("connect");
            let connected = s.connect(&in_b, &theirs(&|_| ()), &new, &note).await;
            assert_eq!(kind(connected), Some(Kind::Conflict));
            tried("keep_request");
            s.keep_request(&in_b).await.unwrap();
            tried("code");
            assert!(s.code(b, &hash(&code)).await.unwrap().is_none());
            tried("redeem");
            assert!(!s.redeem(&new, &pair, now()).await.unwrap());
            tried("refresh");
            assert!(
                s.refresh(b, &hash(&tokens.refresh))
                    .await
                    .unwrap()
                    .is_none()
            );
            tried("rotate");
            let old = Refresh {
                tenant: b,
                hash: hash(&tokens.refresh),
                key: id,
                used_at: None,
            };
            assert_eq!(s.rotate(&old, &pair, now()).await.unwrap(), Rotated::Gone);
            tried("wishes");
            assert!(s.wishes(b, w.ada).await.unwrap().is_empty());
            tried("wishes_of");
            assert!(s.wishes_of(b, id).await.unwrap().is_empty());
            let wish = s.wishes(w.t, w.ada).await.unwrap().remove(0);
            tried("count_wish");
            assert_eq!(kind(s.count_wish(b, id, now()).await), Some(Kind::NotFound));
            tried("add_wish");
            assert!(
                s.add_wish(b, &wish, &note).await.is_err(),
                "no such key in b"
            );
            tried("refuse_wish");
            assert!(!s.refuse_wish(b, wish.id, now(), &note).await.unwrap());
            tried("tidy");
            s.tidy(b, now() + Duration::days(9999)).await.unwrap();

            assert_eq!(one::<String>(&w.db, w.t, of_a).await, before);
            let port = include_str!("../../../core/src/agent/ports.rs");
            let port = port.split("pub trait Store").nth(1).unwrap();
            let port = port.split("\n}\n").next().unwrap();
            let methods = port.split("async fn ").skip(1);
            let methods: BTreeSet<&str> = methods.map(|m| m.split('(').next().unwrap()).collect();
            assert_eq!(methods, done, "try the new method here too");
        })
        .await;
    }
}
