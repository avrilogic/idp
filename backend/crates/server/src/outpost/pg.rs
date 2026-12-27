//! Stores outposts and what they guard in PostgreSQL. Each host is a program:
//! who removes that ends everything below it (provider/pg.rs).

use std::collections::HashMap;

use idp_core::kernel::{Error, Kind, Note, Result, TenantId, Time, Uuid, async_trait, refusal};
use idp_core::outpost::{self, Data, Free, Headers, Host, Joined, Line, Outpost, Picture, Visitor};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::db::{Db, Tx};

pub struct Store(pub Db);

fn changed_meanwhile() -> Error {
    refusal(
        Kind::Conflict,
        "this was changed in the meantime; load it again",
    )
}

fn host(row: &PgRow) -> Result<Host> {
    let free: Vec<String> = row.try_get("free")?;
    Ok(Host {
        program: row.try_get("client_id")?,
        name: row.try_get("name")?,
        host: row.try_get("host")?,
        // One that is no rule any more is not free.
        free: free.iter().filter_map(|f| Free::new(f)).collect(),
        headers: Headers {
            user: row.try_get("user_header")?,
            name: row.try_get("name_header")?,
            email: row.try_get("email_header")?,
            groups: row.try_get("groups_header")?,
        },
        sensitive: row.try_get("sensitive")?,
    })
}

/// By which of its columns an outpost is looked for. Nothing: all of them.
#[derive(Default)]
struct By<'a> {
    id: Option<Uuid>,
    line: Option<&'a [u8]>,
    key: Option<&'a str>,
}

async fn outposts(tx: &mut Tx, by: By<'_>) -> Result<Vec<Outpost>> {
    let t = tx.tenant();
    let rows = sqlx::query(
        "SELECT * FROM outposts WHERE tenant_id = $1 AND ($2::uuid IS NULL OR id = $2) \
             AND ($3::bytea IS NULL OR line = $3) AND ($4::text IS NULL OR key = $4) \
         ORDER BY lower(name), id",
    )
    .bind(t.0)
    .bind(by.id)
    .bind(by.line)
    .bind(by.key)
    .fetch_all(tx.on())
    .await?;
    let mut found = vec![];
    for row in &rows {
        let id: Uuid = row.try_get("id")?;
        let hosts = sqlx::query(
            "SELECT h.*, c.name FROM outpost_hosts h JOIN clients c ON c.tenant_id = h.tenant_id \
                    AND c.id = h.client_id \
             WHERE h.tenant_id = $1 AND h.outpost_id = $2 ORDER BY lower(c.name), h.host",
        )
        .bind(t.0)
        .bind(id)
        .fetch_all(tx.on())
        .await?;
        let line: Option<Vec<u8>> = row.try_get("line")?;
        let key: Option<String> = row.try_get("key")?;
        found.push(Outpost::restore(Data {
            tenant: t,
            id,
            version: row.try_get("version")?,
            name: row.try_get("name")?,
            made_at: row.try_get("made_at")?,
            line: match line {
                Some(hash) => Some(Line {
                    hash,
                    ends_at: row.try_get("line_ends_at")?,
                }),
                None => None,
            },
            joined: match key {
                Some(key) => Some(Joined {
                    key,
                    at: row.try_get("joined_at")?,
                }),
                None => None,
            },
            asked_at: row.try_get("asked_at")?,
            software: row.try_get("software")?,
            hosts: hosts.iter().map(host).collect::<Result<_>>()?,
        }));
    }
    Ok(found)
}

/// Writes the outpost if it follows on what is there.
async fn write(tx: &mut Tx, o: &Data) -> Result<()> {
    let line = o.line.as_ref();
    let saved = sqlx::query(
        "UPDATE outposts SET version = $3, line = $4, line_ends_at = $5, key = $6, joined_at = $7 \
         WHERE tenant_id = $1 AND id = $2 AND version = $3 - 1",
    )
    .bind(o.tenant.0)
    .bind(o.id)
    .bind(o.version)
    .bind(line.map(|l| &l.hash))
    .bind(line.map(|l| l.ends_at))
    .bind(o.joined.as_ref().map(|j| &j.key))
    .bind(o.joined.as_ref().map(|j| j.at))
    .execute(tx.on())
    .await;
    match saved {
        Ok(done) if done.rows_affected() == 1 => Ok(()),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(changed_meanwhile()),
        done => done.map_err(Error::from).and(Err(changed_meanwhile())),
    }
}

#[async_trait]
impl outpost::Store for Store {
    async fn outposts(&self, t: TenantId) -> Result<Vec<Outpost>> {
        outposts(&mut self.0.tenant(t).await?, By::default()).await
    }

    async fn outpost(&self, t: TenantId, id: Uuid) -> Result<Option<Outpost>> {
        let by = By {
            id: Some(id),
            ..By::default()
        };
        Ok(outposts(&mut self.0.tenant(t).await?, by).await?.pop())
    }

    async fn with_line(&self, t: TenantId, hash: &[u8]) -> Result<Option<Outpost>> {
        let by = By {
            line: Some(hash),
            ..By::default()
        };
        Ok(outposts(&mut self.0.tenant(t).await?, by).await?.pop())
    }

    async fn with_key(&self, t: TenantId, key: &str) -> Result<Option<Outpost>> {
        let by = By {
            key: Some(key),
            ..By::default()
        };
        Ok(outposts(&mut self.0.tenant(t).await?, by).await?.pop())
    }

    async fn add(&self, o: &Outpost, note: &Note) -> Result<()> {
        let o = o.data();
        let mut tx = self.0.tenant(o.tenant).await?;
        sqlx::query(
            "INSERT INTO outposts (tenant_id, id, version, name, made_at, line, line_ends_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(o.tenant.0)
        .bind(o.id)
        .bind(o.version)
        .bind(&o.name)
        .bind(o.made_at)
        .bind(o.line.as_ref().map(|l| &l.hash))
        .bind(o.line.as_ref().map(|l| l.ends_at))
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn save(&self, o: &Outpost, note: &Note) -> Result<()> {
        let o = o.data();
        let mut tx = self.0.tenant(o.tenant).await?;
        write(&mut tx, o).await?;
        for h in &o.hosts {
            let free: Vec<&str> = h.free.iter().map(Free::text).collect();
            // Only for a program that is there: whoever removed it meanwhile has
            // removed the host.
            let saved = sqlx::query(
                "INSERT INTO outpost_hosts (tenant_id, client_id, outpost_id, host, free, user_header, \
                                            name_header, email_header, groups_header, sensitive) \
                 SELECT $1, id, $3, $4, $5, $6, $7, $8, $9, $10 FROM clients \
                 WHERE tenant_id = $1 AND id = $2 FOR KEY SHARE \
                 ON CONFLICT (tenant_id, client_id) DO UPDATE \
                 SET free = $5, user_header = $6, name_header = $7, email_header = $8, \
                     groups_header = $9, sensitive = $10",
            )
            .bind(o.tenant.0)
            .bind(&h.program)
            .bind(o.id)
            .bind(&h.host)
            .bind(free)
            .bind(&h.headers.user)
            .bind(&h.headers.name)
            .bind(&h.headers.email)
            .bind(&h.headers.groups)
            .bind(h.sensitive)
            .execute(tx.on())
            .await;
            match saved {
                Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                    let text = "another outpost guards this host";
                    return Err(refusal(Kind::Exists, text));
                }
                done => done.map(drop)?,
            }
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn join(&self, o: &Outpost, note: &Note) -> Result<()> {
        let o = o.data();
        let Some(joined) = &o.joined else {
            return Err(refusal(Kind::Precondition, "it has not joined"));
        };
        let mut tx = self.0.tenant(o.tenant).await?;
        // This first: of two at once the second waits here, and finds it changed.
        write(&mut tx, o).await?;
        for sql in [
            "DELETE FROM client_secrets WHERE tenant_id = $1 AND client_id IN \
                 (SELECT client_id FROM outpost_hosts WHERE tenant_id = $1 AND outpost_id = $2)",
            "DELETE FROM program_tokens WHERE tenant_id = $1 AND client_id IN \
                 (SELECT client_id FROM outpost_hosts WHERE tenant_id = $1 AND outpost_id = $2)",
            "UPDATE clients SET version = version + 1 WHERE tenant_id = $1 AND id IN \
                 (SELECT client_id FROM outpost_hosts WHERE tenant_id = $1 AND outpost_id = $2)",
        ] {
            let done = sqlx::query(sql).bind(o.tenant.0).bind(o.id);
            done.execute(tx.on()).await?;
        }
        sqlx::query(
            "INSERT INTO client_secrets (tenant_id, id, client_id, key, created_at) \
             SELECT tenant_id, gen_random_uuid(), client_id, $3, $4 FROM outpost_hosts \
             WHERE tenant_id = $1 AND outpost_id = $2",
        )
        .bind(o.tenant.0)
        .bind(o.id)
        .bind(&joined.key)
        .bind(joined.at)
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn remove(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        let mut there = false;
        // From the top down, as in provider/pg.rs. The sessions go before the
        // programs: the trigger that tells of it reads those.
        for sql in [
            "SELECT FROM outposts WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
            "SELECT FROM clients WHERE tenant_id = $1 AND id IN (SELECT client_id FROM outpost_hosts \
                 WHERE tenant_id = $1 AND outpost_id = $2) ORDER BY id FOR UPDATE",
            "DELETE FROM service_sessions WHERE tenant_id = $1 AND client_id IN \
                 (SELECT client_id FROM outpost_hosts WHERE tenant_id = $1 AND outpost_id = $2)",
            "DELETE FROM clients WHERE tenant_id = $1 AND id IN \
                 (SELECT client_id FROM outpost_hosts WHERE tenant_id = $1 AND outpost_id = $2)",
            "DELETE FROM outposts WHERE tenant_id = $1 AND id = $2",
        ] {
            let done = sqlx::query(sql).bind(t.0).bind(id).execute(tx.on()).await?;
            there = done.rows_affected() > 0;
        }
        if !there {
            return Err(refusal(Kind::NotFound, "there is no such outpost"));
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn tell(
        &self,
        t: TenantId,
        key: &str,
        (now, software): (Time, &str),
        hash: outpost::Hash,
    ) -> Result<Option<(i64, Picture)>> {
        let mut tx = self.0.tenant(t).await?;
        // Whoever comes second waits here, and then reads what is there by then.
        let row = sqlx::query(
            "SELECT id, name, asked_at, software, told_version, told FROM outposts \
             WHERE tenant_id = $1 AND key = $2 FOR NO KEY UPDATE",
        )
        .bind(t.0)
        .bind(key)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let id: Uuid = row.try_get("id")?;
        let picture = Picture {
            id,
            name: row.try_get("name")?,
            hosts: seen_by(&mut tx, id).await?,
        };
        let (told, before) = (
            hash(&picture.text()),
            row.try_get::<Option<Vec<u8>>, _>("told")?,
        );
        let mut version: i64 = row.try_get("told_version")?;
        let asked: Option<Time> = row.try_get("asked_at")?;
        let same = before.as_ref() == Some(&told);
        let late = asked.is_none_or(|at| now - at > idp_core::kernel::Duration::MINUTE);
        if !same || late || row.try_get::<String, _>("software")? != software {
            version += i64::from(!same);
            sqlx::query(
                "UPDATE outposts SET told_version = $3, told = $4, asked_at = $5, software = $6 \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(t.0)
            .bind(id)
            .bind(version)
            .bind(told)
            .bind(now)
            .bind(software)
            .execute(tx.on())
            .await?;
            tx.commit().await?;
        }
        Ok(Some((version, picture)))
    }
}

/// The hosts of an outpost, each with the people who have been there and may
/// use it.
async fn seen_by(tx: &mut Tx, id: Uuid) -> Result<Vec<(Host, Vec<Visitor>)>> {
    let t = tx.tenant();
    let hosts = sqlx::query(
        "SELECT h.*, c.name FROM outpost_hosts h JOIN clients c ON c.tenant_id = h.tenant_id \
                AND c.id = h.client_id \
         WHERE h.tenant_id = $1 AND h.outpost_id = $2 ORDER BY h.host",
    )
    .bind(t.0)
    .bind(id)
    .fetch_all(tx.on())
    .await?;
    let people = sqlx::query(
        "SELECT k.client_id, a.id, a.name, a.username, e.email, \
                ARRAY(SELECT g.name FROM client_groups c \
                      JOIN group_members m ON m.tenant_id = c.tenant_id AND m.group_id = c.group_id \
                      JOIN groups g ON g.tenant_id = c.tenant_id AND g.id = c.group_id \
                      WHERE c.tenant_id = k.tenant_id AND c.client_id = k.client_id \
                            AND m.account_id = k.account_id ORDER BY lower(g.name), g.id) AS groups \
         FROM outpost_hosts h \
         JOIN client_accounts k ON k.tenant_id = h.tenant_id AND k.client_id = h.client_id \
         JOIN accounts a ON a.tenant_id = k.tenant_id AND a.id = k.account_id AND a.state = 'active' \
         JOIN addresses e ON e.tenant_id = k.tenant_id AND e.account_id = k.account_id AND e.is_primary \
         WHERE h.tenant_id = $1 AND h.outpost_id = $2 AND may_use(k.tenant_id, k.client_id, k.account_id) \
         ORDER BY k.client_id, a.id",
    )
    .bind(t.0)
    .bind(id)
    .fetch_all(tx.on())
    .await?;
    let mut at: HashMap<String, Vec<Visitor>> = HashMap::new();
    for row in &people {
        let visitor = Visitor {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            username: row.try_get("username")?,
            email: row.try_get("email")?,
            groups: row.try_get("groups")?,
        };
        at.entry(row.try_get("client_id")?)
            .or_default()
            .push(visitor);
    }
    let hosts = hosts.iter().map(|row| {
        let host = host(row)?;
        let people = at.remove(&host.program).unwrap_or_default();
        Ok((host, people))
    });
    hosts.collect()
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::{Duration, Origin};
    use idp_core::outpost::Store as _;

    use super::*;
    use crate::db::testdb;
    use crate::secrets::digest;

    fn at(seconds: i64) -> Time {
        Time::UNIX_EPOCH + Duration::seconds(seconds)
    }

    fn note() -> Note {
        Origin::command().note(at(0), "test", "test", "x")
    }

    fn kind<T>(r: Result<T>) -> Option<Kind> {
        r.err().and_then(|e| e.kind())
    }

    async fn run(db: &Db, t: TenantId, sql: &'static str, words: &[&str], ids: &[Uuid]) {
        let mut tx = db.tenant(t).await.unwrap();
        let query = sqlx::query(sql).bind(t.0).bind(words).bind(ids);
        query.execute(tx.on()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn count(db: &Db, t: TenantId, sql: &'static str) -> i64 {
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
    }

    fn next(o: &Outpost, change: impl FnOnce(&mut Data)) -> Outpost {
        let mut data = o.data().clone();
        data.version += 1;
        change(&mut data);
        Outpost::restore(data)
    }

    fn with_line(o: &Outpost) -> Outpost {
        next(o, |d| {
            let (hash, ends_at) = (digest("line"), at(2));
            d.line = Some(Line { hash, ends_at });
        })
    }

    fn with_key(o: &Outpost, key: &str) -> Outpost {
        next(o, |d| {
            let (key, at) = (key.to_owned(), at(1));
            (d.line, d.joined) = (None, Some(Joined { key, at }));
        })
    }

    /// An outpost that has joined with this key.
    async fn joined(s: &Store, t: TenantId, key: &str) -> Outpost {
        let o = Outpost::restore(Data {
            tenant: t,
            id: Uuid::now_v7(),
            version: 1,
            name: "home".into(),
            made_at: at(0),
            line: None,
            joined: None,
            asked_at: None,
            software: String::new(),
            hosts: vec![],
        });
        s.add(&o, &note()).await.unwrap();
        let o = with_key(&o, key);
        s.join(&o, &note()).await.unwrap();
        o
    }

    /// Adds the program for a host, and lets the outpost guard it.
    async fn guards(s: &Store, o: &Outpost, id: &str) -> Outpost {
        let t = o.data().tenant;
        run(
            &s.0,
            t,
            "WITH c AS (INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, proof, \
                                             algorithm, pkce_optional, everybody, created_at) \
                 SELECT $1, $2[1], 1, 'Wiki', '{}', '{}', 'key', 'ES256', false, false, now() \
                 WHERE cardinality($3::uuid[]) = 0) \
             INSERT INTO client_secrets (tenant_id, id, client_id, key, created_at) \
             VALUES ($1, gen_random_uuid(), $2[1], 'old', now())",
            &[id],
            &[],
        )
        .await;
        let new = Host {
            program: id.to_owned(),
            name: "Wiki".into(),
            host: format!("{id}.test"),
            free: vec![Free::new("/health").unwrap()],
            headers: Headers {
                user: "Remote-User".into(),
                ..Headers::default()
            },
            sensitive: true,
        };
        let o = next(o, |d| d.hosts.push(new));
        s.save(&o, &note()).await.unwrap();
        o
    }

    /// Whoever used the line last is the outpost, at all of its hosts; what it
    /// was before is out.
    #[tokio::test]
    async fn a_new_key_is_the_key_of_every_host() {
        testdb::with(async |db| {
            let (s, t) = (Store(db.clone()), testdb::tenant(&db, "a").await);
            let o = guards(&s, &joined(&s, t, "one").await, "wiki").await;
            assert_eq!(s.outposts(t).await.unwrap(), std::slice::from_ref(&o));
            let sql = "INSERT INTO program_tokens (tenant_id, token, client_id, scopes, expires_at) \
                       SELECT $1, 'x', $2[1], '{}', now() WHERE cardinality($3::uuid[]) = 0";
            run(&db, t, sql, &["wiki"], &[]).await;

            let o = with_line(&o);
            s.save(&o, &note()).await.unwrap();
            assert_eq!(kind(s.save(&o, &note()).await), Some(Kind::Conflict));
            let found = s.with_line(t, &digest("line")).await.unwrap();
            assert_eq!(found.as_ref(), Some(&o));

            // Two at once with the same line.
            let (a, b, n) = (with_key(&o, "two"), with_key(&o, "three"), note());
            let (a, b) = tokio::join!(s.join(&a, &n), s.join(&b, &n));
            assert!(a.is_ok() ^ b.is_ok());
            assert_eq!(kind(a.and(b)), Some(Kind::Conflict));
            assert_eq!(s.with_key(t, "one").await.unwrap(), None);
            assert_eq!(s.with_line(t, &digest("line")).await.unwrap(), None);
            let sql = "SELECT count(*) FROM client_secrets WHERE key IN ('two', 'three') \
                       AND (SELECT count(*) FROM client_secrets) = 1 \
                       AND NOT EXISTS (SELECT FROM program_tokens) \
                       AND EXISTS (SELECT FROM clients WHERE version = 2)";
            assert_eq!(count(&db, t, sql).await, 1);
        })
        .await;
    }

    /// An outpost hears of nobody but those who have been at a host and may use
    /// it, and only of groups that have to do with it (T20).
    #[tokio::test]
    async fn an_outpost_is_told_what_it_needs() {
        testdb::with(async |db| {
            let (s, t) = (Store(db.clone()), testdb::tenant(&db, "a").await);
            let o = joined(&s, t, "one").await;
            let tell = async |software: &str| {
                let told = s.tell(t, "one", (at(5), software), digest).await;
                let (version, picture) = told.unwrap().unwrap();
                let people = picture.hosts.into_iter().flat_map(|(_, people)| people);
                let people = people.map(|p| format!("{} {}", p.user(), p.groups.join(",")));
                (version, people.collect::<Vec<_>>())
            };
            assert_eq!(tell("1").await, (1, vec![]));
            assert_eq!(tell("2").await, (1, vec![]), "nothing new");
            let o = guards(&s, &o, "wiki").await;
            assert_eq!(tell("2").await, (2, vec![]));
            guards(&s, &joined(&s, t, "two").await, "files").await;

            let ids: Vec<Uuid> = (0..5).map(|_| Uuid::now_v7()).collect();
            let sql = "WITH a AS (INSERT INTO accounts (tenant_id, id, version, state, name, username, is_admin, created_at) \
                           SELECT $1, i, 1, 'active', n, nullif(n, 'Eve'), false, now() FROM unnest($2, $3) u (n, i) \
                           RETURNING id, name), \
                       e AS (INSERT INTO addresses (tenant_id, id, account_id, email, is_primary, confirmed_at) \
                           SELECT $1, gen_random_uuid(), id, name || '@a.test', true, now() FROM a), \
                       g AS (INSERT INTO groups (tenant_id, id, name) VALUES ($1, $3[1], 'family'), ($1, $3[2], 'work')), \
                       m AS (INSERT INTO group_members (tenant_id, group_id, account_id) \
                           VALUES ($1, $3[1], $3[1]), ($1, $3[2], $3[1]), ($1, $3[1], $3[3])), \
                       c AS (INSERT INTO client_groups (tenant_id, client_id, group_id) VALUES ($1, 'wiki', $3[1])), \
                       b AS (INSERT INTO client_access (tenant_id, client_id, account_id) VALUES ($1, 'wiki', $3[5]), ($1, 'files', $3[2])) \
                       INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since) \
                       VALUES ($1, 'wiki', $3[1], '{}', now()), ($1, 'wiki', $3[2], '{}', now()), \
                              ($1, 'wiki', $3[5], '{}', now()), ($1, 'files', $3[2], '{}', now())";
            run(&db, t, sql, &["ada", "bob", "cyd", "dan", "Eve"], &ids).await;
            // Bob may not use it, Cyd was never there; Eve has no username.
            let there = vec!["ada family".to_owned(), "Eve@a.test ".to_owned()];
            assert_eq!(tell("2").await, (3, there));
            let sql = "UPDATE accounts SET state = 'suspended' \
                       WHERE tenant_id = $1 AND name = $2[1] AND cardinality($3::uuid[]) = 0";
            run(&db, t, sql, &["ada"], &[]).await;
            assert_eq!(tell("2").await, (4, vec!["Eve@a.test ".to_owned()]));
            assert_eq!(s.tell(t, "none", (at(5), ""), digest).await.unwrap(), None);
            let o = s.outpost(t, o.data().id).await.unwrap().unwrap();
            assert_eq!((o.data().asked_at, o.data().software.as_str()), (Some(at(5)), "2"));
        })
        .await;
    }

    #[tokio::test]
    async fn no_method_reaches_into_another_tenant() {
        testdb::with(async |db| {
            let s = Store(db.clone());
            let (a, b) = (
                testdb::tenant(&db, "a").await,
                testdb::tenant(&db, "b").await,
            );
            let o = with_line(&guards(&s, &joined(&s, a, "one").await, "wiki").await);
            s.save(&o, &note()).await.unwrap();
            let id = o.data().id;

            assert!(s.outposts(b).await.unwrap().is_empty());
            assert_eq!(s.outpost(b, id).await.unwrap(), None);
            assert_eq!(s.with_line(b, &digest("line")).await.unwrap(), None);
            assert_eq!(s.with_key(b, "one").await.unwrap(), None);
            assert_eq!(s.tell(b, "one", (at(5), ""), digest).await.unwrap(), None);
            assert_eq!(kind(s.remove(b, id, &note()).await), Some(Kind::NotFound));
            let foreign = next(&o, |d| d.tenant = b);
            assert_eq!(kind(s.save(&foreign, &note()).await), Some(Kind::Conflict));
            assert_eq!(kind(s.join(&foreign, &note()).await), Some(Kind::Conflict));
            assert_eq!(s.outpost(a, id).await.unwrap(), Some(o));

            // With it go its hosts, and what they are.
            s.remove(a, id, &note()).await.unwrap();
            let sql = "SELECT count(*) FROM clients, outpost_hosts, outposts";
            assert_eq!(count(&db, a, sql).await, 0);
            assert_eq!(count(&db, a, "SELECT count(*) FROM clients").await, 0);
            assert_eq!(kind(s.remove(a, id, &note()).await), Some(Kind::NotFound));
        })
        .await;
    }
}
