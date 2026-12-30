//! Stores programs, requests, codes and tokens in PostgreSQL.
//!
//! What hangs below a session goes with it by foreign key: whoever deletes a
//! session, an account or a program ends everything below in the same
//! transaction (FR-061). Locks are taken from the top down: client, service
//! session, code. Whichever way a service session goes, a trigger notes that
//! its program has to hear of it (migration 0007).

use std::collections::HashMap;
use std::sync::Arc;

use idp_core::kernel::{By, Error, Kind, Note, Result, TenantId, Time, Uuid, async_trait, refusal};
use idp_core::provider::{
    self, Access, AccessToken, Asking, AskingData, CODE_KEPT, Client, Code, Data, Known, Logout,
    Offer, OwnToken, PAIRING_KEPT, Pairing, PairingData, PairingState, Params, Proof, Registration,
    Secret, ServiceSession, Software, Stored, Unheard, Visit,
};
use sqlx::Row;
use sqlx::postgres::{PgQueryResult, PgRow};

use crate::db::{Db, Tx};
use crate::seal::{Keys, Place};
use crate::sign;

pub struct Store(pub Db, pub Arc<Keys>);

/// Of the hash that comes with somebody who moves in.
pub const OFFERED: &str = "requests.offered_hash";

fn changed_meanwhile() -> Error {
    refusal(
        Kind::Conflict,
        "this was changed in the meantime; load it again",
    )
}

fn proof(p: Proof) -> &'static str {
    match p {
        Proof::Nothing => "nothing",
        Proof::Secret => "secret",
        Proof::Key => "key",
    }
}

fn to_proof(s: &str) -> Result<Proof> {
    match s {
        "nothing" => Ok(Proof::Nothing),
        "secret" => Ok(Proof::Secret),
        "key" => Ok(Proof::Key),
        _ => Err(std::io::Error::other(format!("unknown proof {s:?}")).into()),
    }
}

fn session(t: TenantId, row: &PgRow) -> Result<ServiceSession> {
    Ok(ServiceSession {
        tenant: t,
        id: row.try_get("id")?,
        session: row.try_get("session_id")?,
        account: row.try_get("account_id")?,
        client: row.try_get("client_id")?,
        live: row.try_get("live")?,
        acr: row.try_get("acr")?,
        amr: row.try_get("amr")?,
        signed_in_at: row.try_get("signed_in_at")?,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
    })
}

/// Writes the lists below a program.
async fn write_lists(tx: &mut Tx, c: &Data) -> Result<()> {
    sqlx::query("DELETE FROM client_secrets WHERE tenant_id = $1 AND client_id = $2")
        .bind(c.tenant.0)
        .bind(&c.id)
        .execute(tx.on())
        .await?;
    for s in &c.secrets {
        let (hash, key) = match &s.known {
            Known::Hash(hash) => (Some(hash), None),
            Known::Key(key) => (None, Some(key)),
        };
        sqlx::query(
            "INSERT INTO client_secrets (tenant_id, id, client_id, hash, key, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(c.tenant.0)
        .bind(s.id)
        .bind(&c.id)
        .bind(hash)
        .bind(key)
        .bind(s.created_at)
        .execute(tx.on())
        .await?;
    }
    // First who comes, then who goes: the database signs out whoever has lost
    // the last way in (migration 0004), and somebody may only have changed it.
    for (sql, ids) in [
        (
            "INSERT INTO client_access (tenant_id, client_id, account_id) SELECT $1, $2, unnest($3::uuid[]) \
             ON CONFLICT DO NOTHING",
            &c.allowed,
        ),
        (
            "INSERT INTO client_groups (tenant_id, client_id, group_id) SELECT $1, $2, unnest($3::uuid[]) \
             ON CONFLICT DO NOTHING",
            &c.groups,
        ),
        (
            "DELETE FROM client_access WHERE tenant_id = $1 AND client_id = $2 AND account_id <> ALL ($3)",
            &c.allowed,
        ),
        (
            "DELETE FROM client_groups WHERE tenant_id = $1 AND client_id = $2 AND group_id <> ALL ($3)",
            &c.groups,
        ),
    ] {
        let done = sqlx::query(sql)
            .bind(c.tenant.0)
            .bind(&c.id)
            .bind(ids)
            .execute(tx.on())
            .await;
        match done {
            Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => {
                return Err(refusal(
                    Kind::NotFound,
                    "one of these people or groups is gone",
                ));
            }
            done => done.map(drop)?,
        }
    }
    Ok(())
}

/// Reads one program, or all of them.
async fn clients(tx: &mut Tx, id: Option<&str>) -> Result<Vec<Client>> {
    let t = tx.tenant();
    let rows = sqlx::query(
        "SELECT c.*, ARRAY(SELECT account_id FROM client_access a WHERE a.tenant_id = c.tenant_id \
                           AND a.client_id = c.id ORDER BY account_id) AS allowed, \
                ARRAY(SELECT group_id FROM client_groups g WHERE g.tenant_id = c.tenant_id \
                      AND g.client_id = c.id ORDER BY group_id) AS groups, r.* \
         FROM clients c CROSS JOIN LATERAL ( \
             SELECT coalesce(bool_or(num_nonnulls(account_id, group_id) = 0), false) AS role_everybody, \
                    coalesce(array_agg(account_id) FILTER (WHERE account_id IS NOT NULL), '{}') AS role_people, \
                    coalesce(array_agg(group_id) FILTER (WHERE group_id IS NOT NULL), '{}') AS role_groups \
             FROM grants g WHERE g.tenant_id = c.tenant_id AND g.client_id = c.id \
                             AND g.taken_at IS NULL AND (g.until IS NULL OR g.until > now())) r \
         WHERE c.tenant_id = $1 AND ($2::text IS NULL OR c.id = $2) \
         ORDER BY lower(c.name), c.id",
    )
    .bind(t.0)
    .bind(id)
    .fetch_all(tx.on())
    .await?;
    let all = sqlx::query(
        "SELECT client_id, id, hash, key, created_at FROM client_secrets \
         WHERE tenant_id = $1 AND ($2::text IS NULL OR client_id = $2) ORDER BY id",
    )
    .bind(t.0)
    .bind(id)
    .fetch_all(tx.on())
    .await?;
    let mut secrets: HashMap<String, Vec<Secret>> = HashMap::new();
    for s in &all {
        let secret = Secret {
            id: s.try_get("id")?,
            known: match s.try_get::<Option<Vec<u8>>, _>("hash")? {
                Some(hash) => Known::Hash(hash),
                None => Known::Key(s.try_get("key")?),
            },
            created_at: s.try_get("created_at")?,
        };
        let whose = s.try_get("client_id")?;
        secrets.entry(whose).or_default().push(secret);
    }
    let clients = rows.iter().map(|row| {
        let id: String = row.try_get("id")?;
        Ok(Client::restore(Data {
            tenant: t,
            version: row.try_get("version")?,
            name: row.try_get("name")?,
            icon: row.try_get("icon")?,
            redirects: row.try_get("redirects")?,
            after_logout: row.try_get("after_logout")?,
            backchannel_logout: row.try_get("backchannel_logout")?,
            everybody: row.try_get("everybody")?,
            allowed: row.try_get("allowed")?,
            groups: row.try_get("groups")?,
            by_role: Access {
                everybody: row.try_get("role_everybody")?,
                people: row.try_get("role_people")?,
                groups: row.try_get("role_groups")?,
            },
            algorithm: sign::to_algorithm(row.try_get("algorithm")?)?,
            proof: to_proof(row.try_get("proof")?)?,
            pkce_optional: row.try_get("pkce_optional")?,
            may_type: row.try_get("may_type")?,
            may_move: row.try_get("may_move")?,
            secrets: secrets.remove(&id).unwrap_or_default(),
            created_at: row.try_get("created_at")?,
            software: Software {
                id: row.try_get("software")?,
                version: row.try_get("software_version")?,
                accounts: row.try_get("software_accounts")?,
            },
            connected_at: row.try_get("connected_at")?,
            proved_at: row.try_get("proved_at")?,
            id,
        }))
    });
    clients.collect()
}

async fn insert(tx: &mut Tx, c: &Data) -> Result<()> {
    let added = sqlx::query(
            "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                  algorithm, proof, pkce_optional, created_at, backchannel_logout, icon, \
                                  may_type, may_move, \
                                  software, software_version, software_accounts, connected_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19) \
             ON CONFLICT DO NOTHING",
        )
        .bind(c.tenant.0)
        .bind(&c.id)
        .bind(c.version)
        .bind(&c.name)
        .bind(&c.redirects)
        .bind(&c.after_logout)
        .bind(c.everybody)
        .bind(sign::algorithm(c.algorithm))
        .bind(proof(c.proof))
        .bind(c.pkce_optional)
        .bind(c.created_at)
        .bind(&c.backchannel_logout)
        .bind(&c.icon)
        .bind(c.may_type)
        .bind(c.may_move)
        .bind(&c.software.id)
        .bind(&c.software.version)
        .bind(&c.software.accounts)
        .bind(c.connected_at)
        .execute(tx.on())
        .await?;
    if added.rows_affected() == 0 {
        return Err(refusal(
            Kind::Exists,
            format!("there is already a program with the id {}", c.id),
        ));
    }
    write_lists(tx, c).await
}

async fn save(tx: &mut Tx, c: &Data) -> Result<()> {
    let saved = sqlx::query(
            "UPDATE clients SET version = $3, name = $4, redirects = $5, after_logout = $6, \
                                everybody = $7, algorithm = $8, proof = $9, pkce_optional = $10, \
                                backchannel_logout = $11, icon = $12, \
                                software = $13, software_version = $14, software_accounts = $15, \
                                proved_at = CASE WHEN connected_at IS NOT DISTINCT FROM $16 THEN proved_at END, \
                                connected_at = $16, may_type = $17, may_move = $18 \
             WHERE tenant_id = $1 AND id = $2 AND version = $3 - 1",
        )
        .bind(c.tenant.0)
        .bind(&c.id)
        .bind(c.version)
        .bind(&c.name)
        .bind(&c.redirects)
        .bind(&c.after_logout)
        .bind(c.everybody)
        .bind(sign::algorithm(c.algorithm))
        .bind(proof(c.proof))
        .bind(c.pkce_optional)
        .bind(&c.backchannel_logout)
        .bind(&c.icon)
        .bind(&c.software.id)
        .bind(&c.software.version)
        .bind(&c.software.accounts)
        .bind(c.connected_at)
        .bind(c.may_type)
        .bind(c.may_move)
        .execute(tx.on())
        .await?;
    if saved.rows_affected() == 0 {
        return Err(changed_meanwhile());
    }
    // Who still waits goes to the new address, never to an old one.
    let waiting = match &c.backchannel_logout {
            Some(address) => sqlx::query(
                "UPDATE logouts SET address = $3, algorithm = $4 WHERE tenant_id = $1 AND client_id = $2",
            )
            .bind(c.tenant.0)
            .bind(&c.id)
            .bind(address)
            .bind(sign::algorithm(c.algorithm)),
            None => sqlx::query("DELETE FROM logouts WHERE tenant_id = $1 AND client_id = $2")
                .bind(c.tenant.0)
                .bind(&c.id),
        };
    waiting.execute(tx.on()).await?;
    sqlx::query("DELETE FROM program_tokens WHERE tenant_id = $1 AND client_id = $2")
        .bind(c.tenant.0)
        .bind(&c.id)
        .execute(tx.on())
        .await?;
    write_lists(tx, c).await?;
    // After the row is locked, so that no offer slips through.
    sqlx::query(
        "DELETE FROM codes WHERE tenant_id = $1 AND redirect <> ALL ($3) AND sid IN \
             (SELECT id FROM service_sessions WHERE tenant_id = $1 AND client_id = $2)",
    )
    .bind(c.tenant.0)
    .bind(&c.id)
    .bind(&c.redirects)
    .execute(tx.on())
    .await?;
    Ok(())
}

fn pairing(t: TenantId, row: &PgRow) -> Result<Pairing> {
    let used: Option<Time> = row.try_get("used_at")?;
    let withdrawn: Option<Time> = row.try_get("withdrawn_at")?;
    Ok(Pairing::restore(PairingData {
        tenant: t,
        id: row.try_get("id")?,
        hash: row.try_get("key")?,
        name: row.try_get("name")?,
        host: row.try_get("host")?,
        renews: row.try_get("renews")?,
        made_by: match row.try_get("made_by")? {
            Some(id) => By::Person(id),
            None => By::Command,
        },
        made_at: row.try_get("made_at")?,
        ends_at: row.try_get("ends_at")?,
        state: match (used, withdrawn) {
            (Some(at), _) => PairingState::Used(at, row.try_get("client_id")?),
            (_, Some(at)) => PairingState::Withdrawn(at),
            _ => PairingState::Open,
        },
        refused_at: row.try_get("refused_at")?,
    }))
}

/// Notes what became of a pairing key, if nothing did before.
async fn close(tx: &mut Tx, p: &PairingData) -> Result<()> {
    let (used, client, withdrawn) = match &p.state {
        PairingState::Open => (None, None, None),
        PairingState::Used(at, client) => (Some(*at), Some(client), None),
        PairingState::Withdrawn(at) => (None, None, Some(*at)),
    };
    let saved = sqlx::query(
        "UPDATE pairings SET used_at = $3, client_id = $4, withdrawn_at = $5, refused_at = $6 \
         WHERE tenant_id = $1 AND id = $2 AND used_at IS NULL AND withdrawn_at IS NULL",
    )
    .bind(p.tenant.0)
    .bind(p.id)
    .bind(used)
    .bind(client)
    .bind(withdrawn)
    .bind(p.refused_at)
    .execute(tx.on())
    .await?;
    match saved.rows_affected() {
        0 => Err(changed_meanwhile()),
        _ => Ok(()),
    }
}

fn asking(t: TenantId, row: &PgRow) -> Result<Asking> {
    Ok(Asking::restore(AskingData {
        tenant: t,
        id: row.try_get("id")?,
        key: row.try_get("key")?,
        code: row.try_get("code")?,
        host: row.try_get("host")?,
        told: Registration {
            name: row.try_get("name")?,
            redirects: row.try_get("redirects")?,
            after_logout: row.try_get("after_logout")?,
            backchannel_logout: row.try_get("backchannel_logout")?,
            software: Software {
                id: row.try_get("software")?,
                version: row.try_get("software_version")?,
                accounts: row.try_get("software_accounts")?,
            },
            ..Registration::default()
        },
        from: row.try_get("from_address")?,
        asked_at: row.try_get("asked_at")?,
        ends_at: row.try_get("ends_at")?,
        refused_at: row.try_get("refused_at")?,
    }))
}

/// One row, or somebody else was faster.
fn one(done: std::result::Result<PgQueryResult, sqlx::Error>) -> Result<()> {
    match done {
        Ok(done) if done.rows_affected() == 0 => Err(changed_meanwhile()),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(changed_meanwhile()),
        done => Ok(done.map(drop)?),
    }
}

#[async_trait]
impl provider::Store for Store {
    async fn insert_client(&self, c: &Client, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(c.data().tenant).await?;
        insert(&mut tx, c.data()).await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn client(&self, t: TenantId, id: &str) -> Result<Option<Client>> {
        let mut tx = self.0.tenant(t).await?;
        Ok(clients(&mut tx, Some(id)).await?.pop())
    }

    async fn clients(&self, t: TenantId) -> Result<Vec<Client>> {
        let mut tx = self.0.tenant(t).await?;
        clients(&mut tx, None).await
    }

    async fn save_client(&self, c: &Client, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(c.data().tenant).await?;
        save(&mut tx, c.data()).await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn remove_client(&self, t: TenantId, id: &str, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        // The sessions go first: the trigger that lets the program know reads
        // its address. The lock keeps new ones out.
        let mut there = false;
        for sql in [
            "SELECT FROM clients WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
            "DELETE FROM service_sessions WHERE tenant_id = $1 AND client_id = $2",
            "DELETE FROM clients WHERE tenant_id = $1 AND id = $2",
        ] {
            let done = sqlx::query(sql).bind(t.0).bind(id).execute(tx.on()).await?;
            there = done.rows_affected() > 0;
        }
        if !there {
            return Err(refusal(Kind::NotFound, "there is no such program"));
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn add_pairing(&self, p: &Pairing, note: &Note) -> Result<()> {
        let p = p.data();
        let made_by = match p.made_by {
            By::Person(id) => Some(id),
            _ => None,
        };
        let mut tx = self.0.tenant(p.tenant).await?;
        sqlx::query(
            "INSERT INTO pairings (tenant_id, id, key, name, host, renews, made_by, made_at, ends_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(p.tenant.0)
        .bind(p.id)
        .bind(&p.hash)
        .bind(&p.name)
        .bind(&p.host)
        .bind(&p.renews)
        .bind(made_by)
        .bind(p.made_at)
        .bind(p.ends_at)
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn pairings(&self, t: TenantId) -> Result<Vec<Pairing>> {
        let mut tx = self.0.tenant(t).await?;
        let rows =
            sqlx::query("SELECT * FROM pairings WHERE tenant_id = $1 ORDER BY made_at DESC, id")
                .bind(t.0)
                .fetch_all(tx.on())
                .await?;
        rows.iter().map(|row| pairing(t, row)).collect()
    }

    async fn pairing(&self, t: TenantId, id: Uuid) -> Result<Option<Pairing>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM pairings WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| pairing(t, &row)).transpose()
    }

    async fn pairing_with_key(&self, t: TenantId, hash: &[u8]) -> Result<Option<Pairing>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM pairings WHERE tenant_id = $1 AND key = $2")
            .bind(t.0)
            .bind(hash)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| pairing(t, &row)).transpose()
    }

    async fn save_pairing(&self, p: &Pairing, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(p.data().tenant).await?;
        close(&mut tx, p.data()).await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn client_with_key(&self, t: TenantId, key: &str) -> Result<Option<Client>> {
        let mut tx = self.0.tenant(t).await?;
        let id: Option<String> = sqlx::query_scalar(
            "SELECT client_id FROM client_secrets WHERE tenant_id = $1 AND key = $2 LIMIT 1",
        )
        .bind(t.0)
        .bind(key)
        .fetch_optional(tx.on())
        .await?;
        match id {
            Some(id) => Ok(clients(&mut tx, Some(&id)).await?.pop()),
            None => Ok(None),
        }
    }

    async fn connect(&self, p: &Pairing, c: &Client, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(c.data().tenant).await?;
        // The pairing key first: of two at once the second waits here, and then
        // finds it used.
        close(&mut tx, p.data()).await?;
        match p.data().renews {
            Some(_) => save(&mut tx, c.data()).await?,
            None => insert(&mut tx, c.data()).await?,
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn askings(&self, t: TenantId, now: Time) -> Result<Vec<Asking>> {
        let mut tx = self.0.tenant(t).await?;
        let sql = "SELECT * FROM askings WHERE tenant_id = $1 AND ends_at > $2 \
                   ORDER BY asked_at DESC, id";
        let rows = sqlx::query(sql).bind(t.0).bind(now);
        let rows = rows.fetch_all(tx.on()).await?;
        rows.iter().map(|row| asking(t, row)).collect()
    }

    async fn add_asking(&self, a: &Asking, beside: usize, note: &Note) -> Result<()> {
        let (a, told) = (a.data(), &a.data().told);
        let mut tx = self.0.tenant(a.tenant).await?;
        // One after the other, so that nobody comes in between the count and the row.
        sqlx::query("SELECT FROM tenants WHERE id = $1 FOR NO KEY UPDATE")
            .bind(a.tenant.0)
            .execute(tx.on())
            .await?;
        sqlx::query("DELETE FROM askings WHERE tenant_id = $1 AND ends_at <= $2")
            .bind(a.tenant.0)
            .bind(a.asked_at)
            .execute(tx.on())
            .await?;
        let there: i64 = sqlx::query_scalar("SELECT count(*) FROM askings WHERE tenant_id = $1")
            .bind(a.tenant.0)
            .fetch_one(tx.on())
            .await?;
        if usize::try_from(there)? != beside {
            return Err(changed_meanwhile());
        }
        let added = sqlx::query(
            "INSERT INTO askings (tenant_id, id, key, code, host, name, redirects, after_logout, \
                                  backchannel_logout, software, software_version, software_accounts, \
                                  from_address, asked_at, ends_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(&a.key)
        .bind(&a.code)
        .bind(&a.host)
        .bind(&told.name)
        .bind(&told.redirects)
        .bind(&told.after_logout)
        .bind(&told.backchannel_logout)
        .bind(&told.software.id)
        .bind(&told.software.version)
        .bind(&told.software.accounts)
        .bind(&a.from)
        .bind(a.asked_at)
        .bind(a.ends_at)
        .execute(tx.on())
        .await;
        one(added)?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn save_asking(&self, a: &Asking, note: Option<&Note>) -> Result<()> {
        let (a, told) = (a.data(), &a.data().told);
        let mut tx = self.0.tenant(a.tenant).await?;
        let saved = sqlx::query(
            "UPDATE askings SET code = $3, host = $4, name = $5, redirects = $6, after_logout = $7, \
                                backchannel_logout = $8, software = $9, software_version = $10, \
                                software_accounts = $11, refused_at = $12 \
             WHERE tenant_id = $1 AND id = $2 AND refused_at IS NULL",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(&a.code)
        .bind(&a.host)
        .bind(&told.name)
        .bind(&told.redirects)
        .bind(&told.after_logout)
        .bind(&told.backchannel_logout)
        .bind(&told.software.id)
        .bind(&told.software.version)
        .bind(&told.software.accounts)
        .bind(a.refused_at)
        .execute(tx.on())
        .await;
        one(saved)?;
        if let Some(note) = note {
            tx.note(note).await?;
        }
        tx.commit().await
    }

    async fn approve(&self, a: &Asking, c: &Client, renews: bool, note: &Note) -> Result<()> {
        let a = a.data();
        let mut tx = self.0.tenant(a.tenant).await?;
        // This first: of two at once the second waits here, and then finds nobody.
        let gone = sqlx::query(
            "DELETE FROM askings WHERE tenant_id = $1 AND id = $2 AND code = $3 AND refused_at IS NULL",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(&a.code)
        .execute(tx.on())
        .await;
        one(gone)?;
        match renews {
            true => save(&mut tx, c.data()).await?,
            false => insert(&mut tx, c.data()).await?,
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn keep_request(&self, r: &Stored) -> Result<()> {
        let mut tx = self.0.tenant(r.tenant).await?;
        let id = Uuid::now_v7();
        let place = Place {
            tenant: r.tenant,
            what: OFFERED,
            row: id,
        };
        let hash = r.hash.as_ref().map(|h| self.1.seal(place, h.as_bytes()));
        let (opened_at, browser) = r.opened.clone().unzip();
        sqlx::query(
            "INSERT INTO requests (tenant_id, reference, client_id, params, pushed, expires_at, \
                                   opened_at, browser, id, offered_hash, agreed) \
             VALUES ($1, $2, $3, $4::jsonb, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(r.tenant.0)
        .bind(&r.reference)
        .bind(&r.client)
        .bind(serde_json::to_string(&r.params.0)?)
        .bind(r.pushed)
        .bind(r.expires_at)
        .bind(opened_at)
        .bind(browser)
        .bind(id)
        .bind(hash.transpose()?)
        .bind(r.agreed)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn open_request(
        &self,
        t: TenantId,
        reference: &[u8],
        browser: &[u8],
        now: Time,
        until: Time,
    ) -> Result<Option<Stored>> {
        let mut tx = self.0.tenant(t).await?;
        // In one statement: of two browsers at once, the second finds it taken.
        let row = sqlx::query(
            "UPDATE requests SET browser = $3, opened_at = coalesce(opened_at, $4), \
                                 expires_at = CASE WHEN opened_at IS NULL THEN $5 ELSE expires_at END \
             WHERE tenant_id = $1 AND reference = $2 AND used_at IS NULL AND expires_at > $4 \
               AND (browser IS NULL OR browser = $3) \
             RETURNING client_id, params::text AS params, pushed, expires_at, opened_at, \
                       id, offered_hash, agreed",
        )
        .bind(t.0)
        .bind(reference)
        .bind(browser)
        .bind(now)
        .bind(until)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        tx.commit().await?;
        let place = Place {
            tenant: t,
            what: OFFERED,
            row: row.try_get("id")?,
        };
        let hash: Option<Vec<u8>> = row.try_get("offered_hash")?;
        let hash = hash.map(|h| self.1.open(place, &h)).transpose()?;
        Ok(Some(Stored {
            tenant: t,
            reference: reference.to_vec(),
            client: row.try_get("client_id")?,
            params: Params(serde_json::from_str(row.try_get("params")?)?),
            pushed: row.try_get("pushed")?,
            expires_at: row.try_get("expires_at")?,
            opened: Some((row.try_get("opened_at")?, browser.to_vec())),
            hash: hash.map(String::from_utf8).transpose()?,
            agreed: row.try_get("agreed")?,
        }))
    }

    async fn agree(
        &self,
        t: TenantId,
        reference: &[u8],
        (account, administrative): (Uuid, bool),
        note: &Note,
    ) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        // The hash has done what it was for.
        let client: Option<String> = sqlx::query_scalar(
            "UPDATE requests SET agreed = $3, offered_hash = NULL \
             WHERE tenant_id = $1 AND reference = $2 AND used_at IS NULL AND expires_at > $4 \
             RETURNING client_id",
        )
        .bind(t.0)
        .bind(reference)
        .bind(account)
        .bind(note.at)
        .fetch_optional(tx.on())
        .await?;
        let Some(client) = client else {
            return Ok(false);
        };
        if administrative {
            sqlx::query(
                "INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since, administrative) \
                 VALUES ($1, $2, $3, '{}', $4, true) \
                 ON CONFLICT (tenant_id, client_id, account_id) DO UPDATE SET administrative = true",
            )
            .bind(t.0)
            .bind(client)
            .bind(account)
            .bind(note.at)
            .execute(tx.on())
            .await?;
        }
        tx.note(note).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn connected(&self, t: TenantId, id: &str) -> Result<(i64, Option<i64>)> {
        let mut tx = self.0.tenant(t).await?;
        let found = sqlx::query_as(
            "SELECT (SELECT count(*) FROM client_accounts k JOIN accounts a ON a.tenant_id = $1 AND a.id = k.account_id \
                     WHERE k.tenant_id = $1 AND k.client_id = $2), \
                    (SELECT kept_there FROM streams WHERE tenant_id = $1 AND client_id = $2)",
        );
        let found = found.bind(t.0).bind(id);
        Ok(found.fetch_one(tx.on()).await?)
    }

    async fn offer(&self, o: &Offer<'_>, note: &Note) -> Result<()> {
        let (s, c) = (o.session, o.client.data());
        let mut tx = self.0.tenant(s.tenant).await?;
        let same = sqlx::query(
            "SELECT FROM clients WHERE tenant_id = $1 AND id = $2 AND version = $3 FOR SHARE",
        )
        .bind(s.tenant.0)
        .bind(&c.id)
        .bind(c.version)
        .fetch_optional(tx.on())
        .await?;
        if same.is_none() {
            return Err(changed_meanwhile());
        }
        // Whoever takes somebody out of a group locks their account first.
        let may: Option<bool> = sqlx::query_scalar(
            "SELECT may_use($1, $2, id) FROM accounts WHERE tenant_id = $1 AND id = $3 FOR SHARE",
        )
        .bind(s.tenant.0)
        .bind(&c.id)
        .bind(s.account)
        .fetch_optional(tx.on())
        .await?;
        if may != Some(true) {
            return Err(changed_meanwhile());
        }
        if let Some(reference) = o.request {
            let used = sqlx::query(
                "UPDATE requests SET used_at = $3 \
                 WHERE tenant_id = $1 AND reference = $2 AND used_at IS NULL",
            )
            .bind(s.tenant.0)
            .bind(reference)
            .bind(s.created_at)
            .execute(tx.on())
            .await?;
            if used.rows_affected() == 0 {
                return Err(changed_meanwhile());
            }
        }
        // The foreign key waits for whoever is ending the session right now,
        // and refuses if it is gone.
        let added = sqlx::query(
            "INSERT INTO service_sessions (tenant_id, id, session_id, account_id, client_id, live, acr, \
                                           amr, signed_in_at, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(s.tenant.0)
        .bind(s.id)
        .bind(s.session)
        .bind(s.account)
        .bind(&s.client)
        .bind(s.live)
        .bind(&s.acr)
        .bind(&s.amr)
        .bind(s.signed_in_at)
        .bind(s.created_at)
        .bind(s.expires_at)
        .execute(tx.on())
        .await;
        match added {
            Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => {
                return Err(changed_meanwhile());
            }
            added => added.map(drop)?,
        }
        sqlx::query(
            "INSERT INTO codes (tenant_id, code, sid, redirect, challenge, nonce, scopes, expires_at, purpose) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(s.tenant.0)
        .bind(&o.code.hash)
        .bind(s.id)
        .bind(&o.code.redirect)
        .bind(&o.code.challenge)
        .bind(&o.code.nonce)
        .bind(&o.code.scopes)
        .bind(o.code.expires_at)
        .bind(&o.code.purpose)
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn code(&self, t: TenantId, hash: &[u8]) -> Result<Option<(Code, ServiceSession)>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query(
            "SELECT s.*, c.redirect, c.challenge, c.nonce, c.scopes, c.purpose, c.expires_at AS code_expires_at, \
                    c.used_at IS NOT NULL AS used \
             FROM codes c JOIN service_sessions s ON s.tenant_id = c.tenant_id AND s.id = c.sid \
             WHERE c.tenant_id = $1 AND c.code = $2",
        )
        .bind(t.0)
        .bind(hash)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let code = Code {
            hash: hash.to_vec(),
            redirect: row.try_get("redirect")?,
            challenge: row.try_get("challenge")?,
            nonce: row.try_get("nonce")?,
            scopes: row.try_get("scopes")?,
            purpose: row.try_get("purpose")?,
            expires_at: row.try_get("code_expires_at")?,
            used: row.try_get("used")?,
        };
        Ok(Some((code, session(t, &row)?)))
    }

    async fn redeem(
        &self,
        code: &Code,
        s: &ServiceSession,
        until: Time,
        token: &AccessToken,
    ) -> Result<bool> {
        let mut tx = self.0.tenant(s.tenant).await?;
        // The program before all. Almost always there is nothing to note, and then
        // no lock either.
        sqlx::query(
            "UPDATE clients SET proved_at = now() WHERE tenant_id = $1 AND id = $2 \
                 AND connected_at IS NOT NULL AND proved_at IS NULL",
        )
        .bind(s.tenant.0)
        .bind(&s.client)
        .execute(tx.on())
        .await?;
        // Then the session: whoever ends it goes the same way down.
        let there = sqlx::query(
            "UPDATE service_sessions SET live = true, expires_at = $3 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(s.tenant.0)
        .bind(s.id)
        .bind(until)
        .execute(tx.on())
        .await?;
        let unused = sqlx::query(
            "UPDATE codes SET used_at = now() WHERE tenant_id = $1 AND code = $2 AND used_at IS NULL",
        )
        .bind(s.tenant.0)
        .bind(&code.hash)
        .execute(tx.on())
        .await?;
        if (there.rows_affected(), unused.rows_affected()) != (1, 1) {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO access_tokens (tenant_id, token, sid, scopes, expires_at) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(s.tenant.0)
        .bind(&token.hash)
        .bind(s.id)
        .bind(&token.scopes)
        .bind(token.expires_at)
        .execute(tx.on())
        .await?;
        // From now on the program hears what becomes of them.
        sqlx::query(
            "INSERT INTO client_accounts AS k (tenant_id, client_id, account_id, scopes, since) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant_id, client_id, account_id) DO UPDATE SET scopes = $4 \
             WHERE k.scopes <> $4",
        )
        .bind(s.tenant.0)
        .bind(&s.client)
        .bind(s.account)
        .bind(&token.scopes)
        .bind(s.created_at)
        .execute(tx.on())
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn end(&self, s: &ServiceSession, note: &Note) -> Result<()> {
        let mut tx = self.0.tenant(s.tenant).await?;
        let ended = sqlx::query("DELETE FROM service_sessions WHERE tenant_id = $1 AND id = $2")
            .bind(s.tenant.0)
            .bind(s.id)
            .execute(tx.on())
            .await?;
        if ended.rows_affected() == 0 {
            return Ok(());
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn service_session(&self, t: TenantId, id: Uuid) -> Result<Option<ServiceSession>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM service_sessions WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| session(t, &row)).transpose()
    }

    async fn token(
        &self,
        t: TenantId,
        hash: &[u8],
    ) -> Result<Option<(AccessToken, ServiceSession)>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query(
            "SELECT s.*, a.scopes, a.expires_at AS token_expires_at \
             FROM access_tokens a JOIN service_sessions s ON s.tenant_id = a.tenant_id AND s.id = a.sid \
             WHERE a.tenant_id = $1 AND a.token = $2",
        )
        .bind(t.0)
        .bind(hash)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let token = AccessToken {
            hash: hash.to_vec(),
            scopes: row.try_get("scopes")?,
            expires_at: row.try_get("token_expires_at")?,
        };
        Ok(Some((token, session(t, &row)?)))
    }

    async fn drop_token(&self, t: TenantId, hash: &[u8]) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query("DELETE FROM access_tokens WHERE tenant_id = $1 AND token = $2")
            .bind(t.0)
            .bind(hash)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }

    async fn add_own_token(&self, t: TenantId, token: &OwnToken) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        // A program that was removed at this moment gets one that nobody knows.
        sqlx::query(
            "INSERT INTO program_tokens (tenant_id, token, client_id, scopes, expires_at) \
             SELECT $1, $2, id, $4, $5 FROM clients WHERE tenant_id = $1 AND id = $3 FOR KEY SHARE",
        )
        .bind(t.0)
        .bind(&token.hash)
        .bind(&token.client)
        .bind(&token.scopes)
        .bind(token.expires_at)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn own_token(&self, t: TenantId, hash: &[u8]) -> Result<Option<OwnToken>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM program_tokens WHERE tenant_id = $1 AND token = $2")
            .bind(t.0)
            .bind(hash)
            .fetch_optional(tx.on())
            .await?;
        let read = |row: PgRow| {
            Ok(OwnToken {
                hash: row.try_get("token")?,
                client: row.try_get("client_id")?,
                scopes: row.try_get("scopes")?,
                expires_at: row.try_get("expires_at")?,
            })
        };
        row.map(read).transpose()
    }

    async fn first_time(&self, t: TenantId, what: &[u8], until: Time) -> Result<bool> {
        let mut tx = self.0.tenant(t).await?;
        let added = sqlx::query(
            "INSERT INTO seen_assertions (tenant_id, assertion, expires_at) VALUES ($1, $2, $3) \
             ON CONFLICT DO NOTHING",
        )
        .bind(t.0)
        .bind(what)
        .bind(until)
        .execute(tx.on())
        .await?;
        tx.commit().await?;
        Ok(added.rows_affected() == 1)
    }

    async fn visits(&self, t: TenantId, account: Uuid) -> Result<Vec<Visit>> {
        let mut tx = self.0.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT s.session_id, s.client_id, c.name, c.icon, max(s.created_at) AS at \
             FROM service_sessions s JOIN clients c ON c.tenant_id = s.tenant_id AND c.id = s.client_id \
             WHERE s.tenant_id = $1 AND s.account_id = $2 AND s.live \
             GROUP BY s.session_id, s.client_id, c.name, c.icon ORDER BY at DESC, s.client_id",
        )
        .bind(t.0)
        .bind(account)
        .fetch_all(tx.on())
        .await?;
        let read = |row: &PgRow| {
            Ok(Visit {
                session: row.try_get("session_id")?,
                client: row.try_get("client_id")?,
                name: row.try_get("name")?,
                icon: row.try_get("icon")?,
                at: row.try_get("at")?,
            })
        };
        rows.iter().map(read).collect()
    }

    async fn unheard(&self, t: TenantId, account: Uuid) -> Result<Vec<Unheard>> {
        let mut tx = self.0.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT c.name, s.asked_at FROM streams s \
             JOIN clients c ON c.tenant_id = s.tenant_id AND c.id = s.client_id \
             WHERE s.tenant_id = $1 AND EXISTS \
                 (SELECT FROM events e WHERE e.tenant_id = $1 AND e.client_id = s.client_id \
                  AND e.account_id = $2 AND e.kind = 'ended') ORDER BY c.name, c.id",
        )
        .bind(t.0)
        .bind(account)
        .fetch_all(tx.on())
        .await?;
        let read = |row: &PgRow| {
            Ok(Unheard {
                name: row.try_get("name")?,
                asked_at: row.try_get("asked_at")?,
            })
        };
        rows.iter().map(read).collect()
    }

    async fn end_visit(
        &self,
        t: TenantId,
        account: Uuid,
        (session, client): (Uuid, &str),
        note: &Note,
    ) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        let ended = sqlx::query(
            "DELETE FROM service_sessions \
             WHERE tenant_id = $1 AND account_id = $2 AND session_id = $3 AND client_id = $4",
        )
        .bind(t.0)
        .bind(account)
        .bind(session)
        .bind(client)
        .execute(tx.on())
        .await?;
        if ended.rows_affected() == 0 {
            return Err(refusal(Kind::NotFound, "you are not signed in there"));
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn next_logout(&self, t: TenantId, now: Time, again: Time) -> Result<Option<Logout>> {
        let mut tx = self.0.tenant(t).await?;
        let row = sqlx::query(
            "UPDATE logouts SET next_at = $3 WHERE tenant_id = $1 AND sid = \
                 (SELECT sid FROM logouts WHERE tenant_id = $1 AND (next_at IS NULL OR next_at <= $2) \
                  ORDER BY next_at NULLS FIRST LIMIT 1 FOR UPDATE SKIP LOCKED) \
             RETURNING *",
        )
        .bind(t.0)
        .bind(now)
        .bind(again)
        .fetch_optional(tx.on())
        .await?;
        tx.commit().await?;
        let read = |row: PgRow| {
            Ok(Logout {
                sid: row.try_get("sid")?,
                account: row.try_get("account_id")?,
                client: row.try_get("client_id")?,
                address: row.try_get("address")?,
                algorithm: sign::to_algorithm(row.try_get("algorithm")?)?,
                tries: row.try_get("tries")?,
            })
        };
        row.map(read).transpose()
    }

    async fn put_off_logout(&self, t: TenantId, sid: Uuid, until: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query(
            "UPDATE logouts SET next_at = $3, tries = tries + 1 WHERE tenant_id = $1 AND sid = $2",
        )
        .bind(t.0)
        .bind(sid)
        .bind(until)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn drop_logout(&self, t: TenantId, sid: Uuid, note: Option<&Note>) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        sqlx::query("DELETE FROM logouts WHERE tenant_id = $1 AND sid = $2")
            .bind(t.0)
            .bind(sid)
            .execute(tx.on())
            .await?;
        if let Some(note) = note {
            tx.note(note).await?;
        }
        tx.commit().await
    }

    async fn tidy(&self, t: TenantId, now: Time) -> Result<()> {
        let mut tx = self.0.tenant(t).await?;
        for (sql, before) in [
            (
                "DELETE FROM requests WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM service_sessions WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM codes WHERE tenant_id = $1 AND used_at <= $2",
                now - CODE_KEPT,
            ),
            (
                "DELETE FROM access_tokens WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM program_tokens WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM seen_assertions WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM pairings WHERE tenant_id = $1 AND ends_at <= $2",
                now - PAIRING_KEPT,
            ),
            (
                "DELETE FROM askings WHERE tenant_id = $1 AND ends_at <= $2",
                now,
            ),
        ] {
            sqlx::query(sql)
                .bind(t.0)
                .bind(before)
                .execute(tx.on())
                .await?;
        }
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use idp_core::kernel::{Algorithm, Duration, Origin};
    use idp_core::provider::Store as _;

    use super::*;
    use crate::db::testdb;

    fn at(seconds: i64) -> Time {
        Time::UNIX_EPOCH + Duration::seconds(seconds)
    }

    fn note() -> Note {
        Origin::command().note(at(0), "test", "test", "x")
    }

    fn kind<T>(r: Result<T>) -> Option<Kind> {
        r.err().and_then(|e| e.kind())
    }

    /// Adds somebody with a session in one browser; both have the same id.
    async fn person(db: &Db, t: TenantId) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = db.tenant(t).await.unwrap();
        for sql in [
            "INSERT INTO accounts (tenant_id, id, version, state, name, is_admin, created_at) \
             VALUES ($1, $2, 1, 'active', 'Ada', false, now())",
            "INSERT INTO sessions (tenant_id, id, account_id, token, created_at, used_at, expires_at, \
                                   signed_in_at, methods, browser, address) \
             VALUES ($1, $2, $2, uuid_send($2), now(), now(), now(), now(), '{password}', '', '')",
        ] {
            let done = sqlx::query(sql).bind(t.0).bind(id).execute(tx.on()).await;
            done.unwrap();
        }
        tx.commit().await.unwrap();
        id
    }

    /// Adds a group with somebody in it.
    async fn group(db: &Db, t: TenantId, who: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = db.tenant(t).await.unwrap();
        for sql in [
            "INSERT INTO groups (tenant_id, id, name) VALUES ($1, $2, $2::text)",
            "INSERT INTO group_members (tenant_id, group_id, account_id) VALUES ($1, $2, $3)",
        ] {
            let query = sqlx::query(sql).bind(t.0).bind(id);
            let query = if sql.contains("$3") {
                query.bind(who)
            } else {
                query
            };
            query.execute(tx.on()).await.unwrap();
        }
        tx.commit().await.unwrap();
        id
    }

    /// Whoever only changes the way in stays; what is on the way to an address
    /// that is gone does not arrive; and nobody gets a code who may not (T10).
    #[tokio::test]
    async fn changes_of_a_program() {
        testdb::with(async |db| {
            let (s, t) = (store_of(&db), testdb::tenant(&db, "a").await);
            let (ada, bob) = (person(&db, t).await, person(&db, t).await);
            let family = group(&db, t, ada).await;
            let c = client(t, vec![ada]);
            s.insert_client(&c, &note()).await.unwrap();
            signed_in(&s, t, &c, ada).await;

            let c = next(&c, |d| (d.allowed, d.groups) = (vec![], vec![family]));
            s.save_client(&c, &note()).await.unwrap();
            assert_eq!(count(&db, t, BELOW).await, 111, "named before, a group now");
            assert_eq!(s.clients(t).await.unwrap(), std::slice::from_ref(&c));

            let c = next(&c, |d| d.redirects = vec!["https://a.test/2".into()]);
            s.save_client(&c, &note()).await.unwrap();
            assert_eq!(count(&db, t, BELOW).await, 101, "the code is gone");

            let bobs = session(t, bob);
            let offer = Offer {
                client: &c,
                request: None,
                session: &bobs,
                code: &code(&[7]),
            };
            let refused = s.offer(&offer, &note()).await;
            assert_eq!(kind(refused), Some(Kind::Conflict));

            let c = next(&c, |d| d.groups = vec![Uuid::now_v7()]);
            let refused = s.save_client(&c, &note()).await;
            assert_eq!(kind(refused), Some(Kind::NotFound));
        })
        .await;
    }

    fn logout(s: &ServiceSession) -> Logout {
        Logout {
            sid: s.id,
            account: s.account,
            client: s.client.clone(),
            address: "https://a.test/out".into(),
            algorithm: Algorithm::Rs256,
            tries: 0,
        }
    }

    /// A program is told once, or as often as it does not take it; at the
    /// address it has now.
    #[tokio::test]
    async fn who_has_to_be_told() {
        testdb::with(async |db| {
            let (s, t) = (store_of(&db), testdb::tenant(&db, "a").await);
            let ada = person(&db, t).await;
            let c = client(t, vec![ada]);
            s.insert_client(&c, &note()).await.unwrap();
            let first = signed_in(&s, t, &c, ada).await;
            let visits = s.visits(t, ada).await.unwrap();
            let there = [(ada, "wiki", "Wiki", at(2))];
            let seen = visits
                .iter()
                .map(|v| (v.session, &*v.client, &*v.name, v.at));
            assert!(seen.eq(there));

            s.end_visit(t, ada, (ada, "wiki"), &note()).await.unwrap();
            assert_eq!(s.visits(t, ada).await.unwrap(), []);
            let again = s.end_visit(t, ada, (ada, "wiki"), &note()).await;
            assert_eq!(kind(again), Some(Kind::NotFound));

            let next = async |now| s.next_logout(t, at(now), at(now + 5)).await.unwrap();
            assert_eq!(next(10).await, Some(logout(&first)));
            assert_eq!(next(14).await, None, "somebody is telling it");
            s.put_off_logout(t, first.id, at(100)).await.unwrap();
            assert_eq!(next(99).await, None);
            let moved = super::tests::next(&c, |d| {
                d.backchannel_logout = Some("https://b.test/out".into());
            });
            s.save_client(&moved, &note()).await.unwrap();
            let second = Logout {
                address: "https://b.test/out".into(),
                tries: 1,
                ..logout(&first)
            };
            assert_eq!(next(100).await, Some(second));
            let quiet = super::tests::next(&moved, |d| d.backchannel_logout = None);
            s.save_client(&quiet, &note()).await.unwrap();
            assert_eq!(next(1000).await, None, "it does not want to hear it");
        })
        .await;
    }

    /// The key, the program and the entry are one: whoever comes second with
    /// the same key changes nothing.
    #[tokio::test]
    async fn a_pairing_key_is_used_once() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let ada = person(&db, t).await;
            let s = store_of(&db);
            let used = |p: &Pairing, id: &str| {
                became(p, |d| d.state = PairingState::Used(at(5), id.into()))
            };
            let named = |id: &str, key: &str| {
                let mut data = client(t, vec![]).data().clone();
                (data.id, data.version, data.proof) = (id.into(), 1, Proof::Key);
                data.secrets.truncate(1);
                data.secrets[0].known = Known::Key(key.into());
                (data.connected_at, data.software.version) = (Some(at(5)), "1.4".into());
                data.software.accounts = vec!["link".into()];
                Client::restore(data)
            };
            let by = By::Person(ada);
            let p = became(&pairing_of(t, None), |d| d.made_by = by);
            s.add_pairing(&p, &note()).await.unwrap();
            assert_eq!(s.pairing(t, p.data().id).await.unwrap(), Some(p.clone()));
            let found = s.pairing_with_key(t, &p.data().hash).await;
            assert_eq!(found.unwrap(), Some(p.clone()));

            let (one, two) = (named("one", "k1"), named("two", "k2"));
            let (by_one, by_two) = (used(&p, "one"), used(&p, "two"));
            let n = note();
            let (a, b) = tokio::join!(s.connect(&by_one, &one, &n), s.connect(&by_two, &two, &n));
            assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
            let lost = if a.is_ok() { b } else { a };
            assert_eq!(kind(lost), Some(Kind::Conflict));
            let all = s.clients(t).await.unwrap();
            let [c] = &all[..] else { panic!("{all:?}") };
            assert!(*c == one || *c == two);
            let kept = s.pairing(t, p.data().id).await.unwrap().unwrap();
            let PairingState::Used(_, id) = &kept.data().state else {
                panic!("{kept:?}")
            };
            assert_eq!(*id, c.data().id);

            // The id is taken: then the key is still open.
            let p = pairing_of(t, None);
            s.add_pairing(&p, &note()).await.unwrap();
            let same = named(&c.data().id, "k3");
            let done = s.connect(&used(&p, &c.data().id), &same, &note()).await;
            assert_eq!(kind(done), Some(Kind::Exists));
            assert_eq!(s.pairing(t, p.data().id).await.unwrap(), Some(p));

            assert_eq!(s.client_with_key(t, "k3").await.unwrap(), None);
            // Connected anew: the old key finds nothing any more.
            let p = pairing_of(t, Some(&c.data().id));
            s.add_pairing(&p, &note()).await.unwrap();
            let Known::Key(old) = &c.data().secrets[0].known else {
                panic!()
            };
            let renewed = next(c, |d| {
                d.secrets[0].id = Uuid::now_v7();
                d.secrets[0].known = Known::Key("k4".into());
                d.connected_at = Some(at(6));
            });
            let done = s.connect(&used(&p, &c.data().id), &renewed, &note()).await;
            done.unwrap();
            assert_eq!(s.client_with_key(t, old).await.unwrap(), None);
            assert_eq!(
                s.client_with_key(t, "k4").await.unwrap(),
                Some(renewed.clone())
            );

            // Nothing more becomes of a key.
            let late = became(&p, |d| d.state = PairingState::Withdrawn(at(7)));
            assert_eq!(
                kind(s.save_pairing(&late, &note()).await),
                Some(Kind::Conflict)
            );
            s.tidy(t, at(60) + PAIRING_KEPT - Duration::SECOND)
                .await
                .unwrap();
            assert_eq!(s.pairings(t).await.unwrap().len(), 3);
            s.tidy(t, at(60) + PAIRING_KEPT).await.unwrap();
            assert_eq!(s.pairings(t).await.unwrap(), []);
        })
        .await;
    }

    /// That it works is noted with the first who signs in after it connected,
    /// and a change of its settings keeps that.
    #[tokio::test]
    async fn proved_by_the_first_who_signs_in() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let s = store_of(&db);
            let ada = person(&db, t).await;
            let proved = async || {
                let c = s.client(t, "wiki").await.unwrap().unwrap();
                c.data().proved_at.is_some()
            };
            let c = client(t, vec![ada]);
            s.insert_client(&c, &note()).await.unwrap();
            signed_in(&s, t, &c, ada).await;
            assert!(!proved().await, "it did not connect itself");

            let c = next(&c, |d| d.connected_at = Some(at(5)));
            s.save_client(&c, &note()).await.unwrap();
            assert!(!proved().await);
            let session = session(t, ada);
            let code = code(&[7]);
            let offer = Offer {
                client: &c,
                request: None,
                session: &session,
                code: &code,
            };
            s.offer(&offer, &note()).await.unwrap();
            assert!(!proved().await, "a code alone went through the browser");
            let done = s.redeem(&code, &session, at(1000), &token(&[8])).await;
            assert!(done.unwrap() && proved().await);

            let c = next(&c, |d| d.name = "Notes".into());
            s.save_client(&c, &note()).await.unwrap();
            assert!(proved().await);
            let c = next(&c, |d| d.connected_at = Some(at(6)));
            s.save_client(&c, &note()).await.unwrap();
            assert!(!proved().await, "it has another key");
        })
        .await;
    }

    async fn end_session(db: &Db, t: TenantId, id: Uuid) {
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query("DELETE FROM sessions WHERE id = $1")
            .bind(id)
            .execute(tx.on())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn client(t: TenantId, allowed: Vec<Uuid>) -> Client {
        let secret = |known| Secret {
            id: Uuid::now_v7(),
            known,
            created_at: at(0),
        };
        Client::restore(Data {
            tenant: t,
            id: "wiki".into(),
            version: 1,
            name: "Wiki".into(),
            icon: "book-open".into(),
            redirects: vec!["https://a.test/1".into(), "https://a.test/2".into()],
            after_logout: vec![],
            backchannel_logout: Some("https://a.test/out".into()),
            everybody: false,
            allowed,
            groups: vec![],
            by_role: Access::default(),
            algorithm: Algorithm::Rs256,
            proof: Proof::Secret,
            pkce_optional: true,
            may_type: true,
            may_move: false,
            secrets: vec![
                secret(Known::Hash(vec![1, 2])),
                secret(Known::Key("{}".into())),
            ],
            created_at: at(0),
            software: Software::default(),
            connected_at: None,
            proved_at: None,
        })
    }

    fn store_of(db: &Db) -> Store {
        let keys = Keys::parse(&Keys::new_line()).unwrap();
        Store(db.clone(), Arc::new(keys))
    }

    fn next(c: &Client, change: impl FnOnce(&mut Data)) -> Client {
        let mut data = c.data().clone();
        data.version += 1;
        change(&mut data);
        Client::restore(data)
    }

    fn pairing_of(t: TenantId, renews: Option<&str>) -> Pairing {
        Pairing::restore(PairingData {
            tenant: t,
            id: Uuid::now_v7(),
            hash: Uuid::now_v7().as_bytes().to_vec(),
            name: "Wiki".into(),
            host: "a.test".into(),
            renews: renews.map(str::to_owned),
            made_by: By::Command,
            made_at: at(1),
            ends_at: at(60),
            state: PairingState::Open,
            refused_at: None,
        })
    }

    fn asking_of(t: TenantId) -> Asking {
        Asking::restore(AskingData {
            tenant: t,
            id: Uuid::now_v7(),
            key: "{}".into(),
            code: "WDJBMJHT".into(),
            host: "a.test".into(),
            told: Registration {
                name: "Wiki".into(),
                redirects: vec!["https://a.test/1".into()],
                ..Registration::default()
            },
            from: "10.0.0.1".into(),
            asked_at: at(1),
            ends_at: at(60),
            refused_at: None,
        })
    }

    fn became(p: &Pairing, change: impl FnOnce(&mut PairingData)) -> Pairing {
        let mut data = p.data().clone();
        change(&mut data);
        Pairing::restore(data)
    }

    fn session(t: TenantId, who: Uuid) -> ServiceSession {
        ServiceSession {
            tenant: t,
            id: Uuid::now_v7(),
            session: who,
            account: who,
            client: "wiki".into(),
            live: false,
            acr: "1".into(),
            amr: vec!["pwd".into()],
            signed_in_at: at(1),
            created_at: at(2),
            expires_at: at(62),
        }
    }

    fn code(hash: &[u8]) -> Code {
        Code {
            hash: hash.to_vec(),
            redirect: "https://a.test/1".into(),
            challenge: Some("c".into()),
            nonce: None,
            scopes: vec!["openid".into()],
            purpose: None,
            expires_at: at(62),
            used: false,
        }
    }

    fn token(hash: &[u8]) -> AccessToken {
        AccessToken {
            hash: hash.to_vec(),
            scopes: vec!["openid".into()],
            expires_at: at(600),
        }
    }

    fn request(t: TenantId, reference: &[u8]) -> Stored {
        Stored {
            tenant: t,
            reference: reference.to_vec(),
            client: "wiki".into(),
            params: Params(vec![("state".into(), "ä&\"".into())]),
            pushed: true,
            hash: Some("$argon2id$x".into()),
            expires_at: at(90),
            opened: None,
            agreed: None,
        }
    }

    /// A program and somebody who has redeemed the code `[1]` for the token
    /// `[2]` there.
    async fn signed_in(s: &Store, t: TenantId, c: &Client, who: Uuid) -> ServiceSession {
        let session = session(t, who);
        let code = code(&[1]);
        let offer = Offer {
            client: c,
            request: None,
            session: &session,
            code: &code,
        };
        s.offer(&offer, &note()).await.unwrap();
        let done = s.redeem(&code, &session, at(1000), &token(&[2])).await;
        assert!(done.unwrap());
        session
    }

    async fn count(db: &Db, t: TenantId, sql: &'static str) -> i64 {
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
    }

    const BELOW: &str = "SELECT (SELECT count(*) FROM service_sessions) * 100 \
                         + (SELECT count(*) FROM codes) * 10 + (SELECT count(*) FROM access_tokens)";

    #[tokio::test]
    async fn what_is_written_comes_back() {
        testdb::with(async |db| {
            let (s, t) = (store_of(&db), testdb::tenant(&db, "a").await);
            let ada = person(&db, t).await;
            let c = client(t, vec![ada]);
            s.insert_client(&c, &note()).await.unwrap();
            assert_eq!(kind(s.insert_client(&c, &note()).await), Some(Kind::Exists));
            assert_eq!(s.client(t, "wiki").await.unwrap().unwrap(), c);
            assert_eq!(s.client(t, "other").await.unwrap(), None);

            let c = next(&c, |d| {
                d.name = "Other".into();
                d.icon = String::new();
                d.secrets.truncate(1);
            });
            s.save_client(&c, &note()).await.unwrap();
            assert_eq!(s.client(t, "wiki").await.unwrap().unwrap(), c);
            assert_eq!(kind(s.save_client(&c, &note()).await), Some(Kind::Conflict));

            // The first browser has a request for itself, and longer.
            let r = request(t, &[9]);
            s.keep_request(&r).await.unwrap();
            let open = async |browser: &[u8], now| {
                let until = at(now + 900);
                let found = s.open_request(t, &[9], browser, at(now), until).await;
                found.unwrap()
            };
            let mine = Stored {
                expires_at: at(910),
                opened: Some((at(10), vec![1])),
                ..r
            };
            assert_eq!(open(&[1], 10).await, Some(mine.clone()));
            assert_eq!(open(&[1], 500).await, Some(mine), "it does not grow");
            let sealed = "SELECT count(*) FROM requests WHERE position('argon2id' IN encode(offered_hash, 'escape')) = 0";
            assert_eq!(count(&db, t, sealed).await, 1, "T29");
            let yes = s.agree(t, &[9], (ada, true), &note()).await;
            assert!(yes.unwrap());
            let agreed = open(&[1], 500).await.unwrap();
            assert_eq!((agreed.agreed, agreed.hash), (Some(ada), None));
            assert_eq!(s.connected(t, "wiki").await.unwrap(), (1, None));
            assert_eq!(open(&[2], 500).await, None);
            assert_eq!(open(&[1], 910).await, None);

            let session = session(t, ada);
            let mut code = code(&[1]);
            let offer = Offer {
                client: &c,
                request: Some(&[9]),
                session: &session,
                code: &code,
            };
            s.offer(&offer, &note()).await.unwrap();
            assert_eq!(open(&[1], 500).await, None, "used up");
            assert!(!s.agree(t, &[9], (ada, true), &note()).await.unwrap());
            assert_eq!(kind(s.offer(&offer, &note()).await), Some(Kind::Conflict));
            let found = s.code(t, &[1]).await.unwrap();
            assert_eq!(found, Some((code.clone(), session.clone())));

            let done = s.redeem(&code, &session, at(1000), &token(&[2])).await;
            assert!(done.unwrap());
            code.used = true;
            let live = ServiceSession {
                live: true,
                expires_at: at(1000),
                ..session.clone()
            };
            let found = s.code(t, &[1]).await.unwrap();
            assert_eq!(found, Some((code, live.clone())));
            let found = s.token(t, &[2]).await.unwrap();
            assert_eq!(found, Some((token(&[2]), live.clone())));
            let found = s.service_session(t, session.id).await.unwrap();
            assert_eq!(found, Some(live));

            assert!(s.first_time(t, &[5], at(100)).await.unwrap());
            assert!(!s.first_time(t, &[5], at(100)).await.unwrap());
            s.tidy(t, at(100)).await.unwrap();
            assert!(s.first_time(t, &[5], at(100)).await.unwrap());
            assert_eq!(count(&db, t, BELOW).await, 111);
            s.tidy(t, at(999)).await.unwrap();
            assert_eq!(s.token(t, &[2]).await.unwrap(), None);
            s.tidy(t, at(1000)).await.unwrap();
            assert_eq!(count(&db, t, BELOW).await, 0);
        })
        .await;
    }

    /// FR-061: nothing below a session outlives it, whoever ends it.
    #[tokio::test]
    async fn what_ends_with_what() {
        testdb::with(async |db| {
            let s = store_of(&db);
            for ends in [
                "session",
                "account",
                "assignment",
                "everybody",
                "left",
                "group",
                "program",
                "itself",
            ] {
                let t = testdb::tenant(&db, ends).await;
                let (ada, bob) = (person(&db, t).await, person(&db, t).await);
                let by_group = ends == "left" || ends == "group";
                let mut c = client(t, vec![ada, bob]);
                if by_group {
                    let g = group(&db, t, ada).await;
                    c = next(&c, |d| (d.allowed, d.groups) = (vec![bob], vec![g]));
                }
                if ends == "everybody" {
                    c = next(&c, |d| (d.allowed, d.everybody) = (vec![], true));
                }
                s.insert_client(&c, &note()).await.unwrap();
                let session = signed_in(&s, t, &c, ada).await;
                let bobs = super::tests::session(t, bob);
                let code = code(&[3]);
                let offer = Offer {
                    client: &c,
                    request: None,
                    session: &bobs,
                    code: &code,
                };
                s.offer(&offer, &note()).await.unwrap();
                assert_eq!(count(&db, t, BELOW).await, 221);

                match ends {
                    "session" => end_session(&db, t, ada).await,
                    "account" => {
                        let mut tx = db.tenant(t).await.unwrap();
                        let gone = sqlx::query("DELETE FROM accounts WHERE id = $1").bind(ada);
                        gone.execute(tx.on()).await.unwrap();
                        tx.commit().await.unwrap();
                    }
                    "assignment" => {
                        let c = next(&c, |d| d.allowed = vec![bob]);
                        s.save_client(&c, &note()).await.unwrap();
                    }
                    "everybody" => {
                        let c = next(&c, |d| (d.allowed, d.everybody) = (vec![bob], false));
                        s.save_client(&c, &note()).await.unwrap();
                    }
                    "left" | "group" => {
                        let mut tx = db.tenant(t).await.unwrap();
                        let gone = match ends {
                            "left" => sqlx::query("DELETE FROM group_members"),
                            _ => sqlx::query("DELETE FROM groups"),
                        };
                        gone.execute(tx.on()).await.unwrap();
                        tx.commit().await.unwrap();
                    }
                    "program" => s.remove_client(t, "wiki", &note()).await.unwrap(),
                    _ => s.end(&session, &note()).await.unwrap(),
                }
                let left = if ends == "program" { 0 } else { 110 };
                assert_eq!(count(&db, t, BELOW).await, left, "{ends}");
                assert_eq!(s.token(t, &[2]).await.unwrap(), None, "{ends}");
                // The program hears of Ada, and not of Bob, whose code it has
                // never seen (FR-050).
                let told = s.next_logout(t, at(10), at(20)).await.unwrap();
                assert_eq!(told, Some(logout(&session)), "{ends}");
                assert_eq!(s.next_logout(t, at(10), at(20)).await.unwrap(), None);
            }
        })
        .await;
    }

    /// Several at the same moment: one wins, and nothing is left behind.
    #[tokio::test]
    async fn at_the_same_time() {
        testdb::with(async |db| {
            let t = testdb::tenant(&db, "a").await;
            let ada = person(&db, t).await;
            let c = client(t, vec![ada]);
            store_of(&db).insert_client(&c, &note()).await.unwrap();

            // A code redeemed eight times, and a request opened by eight.
            let s = session(t, ada);
            let store = store_of(&db);
            let offer = Offer {
                client: &c,
                request: None,
                session: &s,
                code: &code(&[1]),
            };
            store.offer(&offer, &note()).await.unwrap();
            store.keep_request(&request(t, &[9])).await.unwrap();
            let tasks: Vec<_> = (0..8)
                .map(|i: u8| {
                    let (store, s) = (Store(db.clone(), store.1.clone()), s.clone());
                    tokio::spawn(async move {
                        let (code, token) = (code(&[1]), token(&[i]));
                        let redeemed = store.redeem(&code, &s, at(1000), &token);
                        let redeemed = redeemed.await.unwrap();
                        let opened = store.open_request(t, &[9], &[i], at(1), at(2)).await;
                        (redeemed, opened.unwrap().is_some())
                    })
                })
                .collect();
            let (mut redeemed, mut opened) = (0, 0);
            for task in tasks {
                let (r, o) = task.await.unwrap();
                redeemed += u32::from(r);
                opened += u32::from(o);
            }
            assert_eq!((redeemed, opened), (1, 1));

            // Whoever signs out while a code comes and is redeemed is out.
            for round in 0..10u8 {
                let who = person(&db, t).await;
                let now = store.client(t, "wiki").await.unwrap().unwrap();
                let c = next(&now, |d| d.allowed.push(who));
                store.save_client(&c, &note()).await.unwrap();
                let (first, second) = (session(t, who), session(t, who));
                let codes = [code(&[100 + round]), code(&[200 + round])];
                let offer = |session, code| Offer {
                    client: &c,
                    request: None,
                    session,
                    code,
                };
                let one = offer(&first, &codes[0]);
                store.offer(&one, &note()).await.unwrap();
                let (two, note) = (offer(&second, &codes[1]), note());
                let token = token(&[50 + round]);
                let (offered, redeemed, ()) = tokio::join!(
                    store.offer(&two, &note),
                    store.redeem(&codes[0], &first, at(1000), &token),
                    end_session(&db, t, who),
                );
                assert!(matches!(kind(offered), None | Some(Kind::Conflict)));
                redeemed.unwrap();
                for id in [first.id, second.id] {
                    assert_eq!(store.service_session(t, id).await.unwrap(), None);
                }
            }
        })
        .await;
    }

    /// FR-002, T24: whoever holds the ids and tokens of one tenant finds and
    /// changes nothing with them in another.
    #[tokio::test]
    async fn no_method_reaches_into_another_tenant() {
        testdb::with(async |db| {
            let (a, b) = (
                testdb::tenant(&db, "a").await,
                testdb::tenant(&db, "b").await,
            );
            let s = store_of(&db);
            let ada = person(&db, a).await;
            let c = client(a, vec![ada]);
            s.insert_client(&c, &note()).await.unwrap();
            let mine = signed_in(&s, a, &c, ada).await;
            s.keep_request(&request(a, &[9])).await.unwrap();
            s.first_time(a, &[5], at(9)).await.unwrap();
            let over = Uuid::now_v7();
            let mut tx = db.tenant(a).await.unwrap();
            let kept = sqlx::query(
                "INSERT INTO logouts (tenant_id, sid, account_id, client_id, address, algorithm) \
                 VALUES ($1, $2, $2, 'wiki', '', 'RS256')",
            );
            let kept = kept.bind(a.0).bind(over).execute(tx.on());
            kept.await.unwrap();
            tx.commit().await.unwrap();

            const OF_A: &str = "SELECT (SELECT count(*) FROM logouts WHERE next_at IS NULL) * 1000000 \
                 + (SELECT sum(version) FROM clients)::bigint * 100000 \
                 + (SELECT count(*) FROM requests WHERE opened_at IS NULL) * 10000 \
                 + (SELECT count(*) FROM seen_assertions) * 1000 \
                 + (SELECT count(*) FROM service_sessions WHERE live) * 100 \
                 + (SELECT count(*) FROM codes WHERE used_at IS NOT NULL) * 10 \
                 + (SELECT count(*) FROM access_tokens)";
            assert_eq!(count(&db, a, OF_A).await, 1_111_111);

            let in_b = ServiceSession {
                tenant: b,
                ..mine.clone()
            };
            let mut done = BTreeSet::new();
            let mut tried = |method: &'static str| assert!(done.insert(method));
            tried("client");
            assert_eq!(s.client(b, "wiki").await.unwrap(), None);
            tried("clients");
            assert_eq!(s.clients(b).await.unwrap(), []);
            tried("save_client");
            let changed = next(&c, |d| d.tenant = b);
            let saved = s.save_client(&changed, &note()).await;
            assert_eq!(kind(saved), Some(Kind::Conflict));
            tried("remove_client");
            let removed = s.remove_client(b, "wiki", &note()).await;
            assert_eq!(kind(removed), Some(Kind::NotFound));
            tried("agree");
            assert!(!s.agree(b, &[9], (ada, true), &note()).await.unwrap());
            tried("connected");
            assert_eq!(s.connected(b, "wiki").await.unwrap(), (0, None));
            tried("open_request");
            let opened = s.open_request(b, &[9], &[1], at(1), at(2)).await;
            assert_eq!(opened.unwrap(), None);
            tried("offer");
            let code = code(&[1]);
            let offer = Offer {
                client: &c,
                request: Some(&[9]),
                session: &in_b,
                code: &code,
            };
            assert_eq!(kind(s.offer(&offer, &note()).await), Some(Kind::Conflict));
            tried("code");
            assert_eq!(s.code(b, &[1]).await.unwrap(), None);
            tried("redeem");
            let redeemed = s.redeem(&code, &in_b, at(9999), &token(&[3])).await;
            assert!(!redeemed.unwrap());
            tried("end");
            s.end(&in_b, &note()).await.unwrap();
            tried("service_session");
            assert_eq!(s.service_session(b, mine.id).await.unwrap(), None);
            tried("token");
            assert_eq!(s.token(b, &[2]).await.unwrap(), None);
            tried("visits");
            assert_eq!(s.visits(b, ada).await.unwrap(), []);
            tried("end_visit");
            let ended = s.end_visit(b, ada, (ada, "wiki"), &note()).await;
            assert_eq!(kind(ended), Some(Kind::NotFound));
            tried("unheard");
            assert_eq!(s.unheard(b, ada).await.unwrap(), []);
            tried("add_own_token");
            let own = |client: &str| OwnToken {
                hash: vec![7],
                client: client.into(),
                scopes: vec![],
                expires_at: at(9),
            };
            s.add_own_token(b, &own("wiki")).await.unwrap();
            s.add_own_token(a, &own("wiki")).await.unwrap();
            tried("own_token");
            assert_eq!(s.own_token(b, &[7]).await.unwrap(), None);
            assert_eq!(s.own_token(a, &[7]).await.unwrap(), Some(own("wiki")));
            tried("next_logout");
            let next = s.next_logout(b, at(1 << 30), at(1 << 30)).await;
            assert_eq!(next.unwrap(), None);
            tried("put_off_logout");
            s.put_off_logout(b, over, at(9)).await.unwrap();
            tried("drop_logout");
            s.drop_logout(b, over, None).await.unwrap();
            tried("drop_token");
            s.drop_token(b, &[2]).await.unwrap();
            tried("first_time");
            assert!(s.first_time(b, &[5], at(9)).await.unwrap());
            let hers = pairing_of(a, None);
            s.add_pairing(&hers, &note()).await.unwrap();
            tried("pairings");
            assert_eq!(s.pairings(b).await.unwrap(), []);
            tried("pairing");
            assert_eq!(s.pairing(b, hers.data().id).await.unwrap(), None);
            tried("pairing_with_key");
            let found = s.pairing_with_key(b, &hers.data().hash).await;
            assert_eq!(found.unwrap(), None);
            tried("save_pairing");
            let taken = became(&hers, |d| {
                (d.tenant, d.state) = (b, PairingState::Withdrawn(at(3)));
            });
            assert_eq!(kind(s.save_pairing(&taken, &note()).await), Some(Kind::Conflict));
            tried("client_with_key");
            assert_eq!(s.client_with_key(b, "{}").await.unwrap(), None);
            tried("connect");
            let new = client(b, vec![]);
            let used = became(&hers, |d| {
                (d.tenant, d.state) = (b, PairingState::Used(at(3), "wiki".into()));
            });
            assert_eq!(kind(s.connect(&used, &new, &note()).await), Some(Kind::Conflict));
            assert_eq!(s.clients(b).await.unwrap(), [], "nor is it half done");
            tried("add_pairing");
            // Its place in the list, not its key, belongs to a tenant.
            let other = pairing_of(b, None);
            s.add_pairing(&other, &note()).await.unwrap();
            let waits = asking_of(a);
            s.add_asking(&waits, 0, &note()).await.unwrap();
            tried("askings");
            assert_eq!(s.askings(b, at(1)).await.unwrap(), []);
            tried("save_asking");
            let mut data = waits.data().clone();
            (data.tenant, data.refused_at) = (b, Some(at(3)));
            let refused = Asking::restore(data.clone());
            let saved = s.save_asking(&refused, Some(&note())).await;
            assert_eq!(kind(saved), Some(Kind::Conflict));
            tried("approve");
            data.refused_at = None;
            let same = Asking::restore(data);
            for renews in [false, true] {
                let done = s.approve(&same, &new, renews, &note()).await;
                assert_eq!(kind(done), Some(Kind::Conflict));
            }
            assert_eq!(s.clients(b).await.unwrap(), [], "nor is it half done");
            tried("add_asking");
            // Nobody else's fill the list, and the same key may ask in both.
            s.add_asking(&same, 0, &note()).await.unwrap();
            tried("tidy");
            s.tidy(b, at(1 << 30)).await.unwrap();
            assert_eq!(s.askings(b, at(1)).await.unwrap(), []);
            // Another world may have a program with the same id.
            tried("insert_client");
            let same = client(b, vec![]);
            s.insert_client(&same, &note()).await.unwrap();
            tried("keep_request");
            s.keep_request(&request(b, &[9])).await.unwrap();

            assert_eq!(
                count(&db, a, OF_A).await,
                1_111_111,
                "nothing of a has changed"
            );
            assert_eq!(s.pairings(a).await.unwrap(), [hers]);
            assert_eq!(s.askings(a, at(1)).await.unwrap(), [waits]);

            let port = include_str!("../../../core/src/provider/ports.rs");
            let port = port.split("pub trait Store").nth(1).unwrap();
            let port = port.split("\n}").next().unwrap();
            let methods = port.split("async fn ").skip(1);
            let methods: BTreeSet<_> = methods.map(|m| m.split('(').next().unwrap()).collect();
            assert!(methods.len() > 10);
            assert_eq!(methods, done, "try the new method here too");
        })
        .await;
    }
}
