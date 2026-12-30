//! Stores accounts, attempts, limits and sessions in PostgreSQL. What somebody
//! could sign in with is sealed on its way in.
//!
//! Every query names the tenant, although row level security would hide the
//! others anyway: one net for the error, one for the mistake (T24).
//!
//! Locks are taken in one order: network, account, log.

use std::sync::Arc;

use idp_core::account::{
    self, Account, Act, App, Asked, Attempt, Challenge, Data, Email, Ends, Finish, First, Found,
    Group, Guess, HERE_WINDOW, Invitation, Link, Listed, MAIL_WINDOW, Mailed, Method,
    NETWORK_WINDOW, PROGRAM_WINDOW, Passkey, Purpose, SESSION_UNUSED, Secret, Session, State,
    Tally, Vouched,
};
use idp_core::kernel::{
    Actor, Error, Kind, Note, Result, TenantId, Time, Uuid, async_trait, refusal,
};
use sqlx::Row;
use sqlx::postgres::{PgQueryResult, PgRow};

use crate::db::{Db, Tx};
use crate::seal::{Keys, Place};

pub struct Store {
    pub db: Db,
    pub keys: Arc<Keys>,
}

// The sealed columns.
const PASSWORD: &str = "accounts.password";
const SEED: &str = "accounts.app_seed";
const RECOVERY: &str = "accounts.recovery";
const CODE: &str = "mail_codes.code";

/// The length of a hash of a recovery code.
const HASH: usize = 32;

fn changed_meanwhile() -> Error {
    refusal(
        Kind::Conflict,
        "this account was changed in the meantime; load it again",
    )
}

fn to_state(s: &str) -> Result<State> {
    match s {
        "active" => Ok(State::Active),
        "suspended" => Ok(State::Suspended),
        "leaving" => Ok(State::Leaving),
        _ => Err(std::io::Error::other(format!("unknown state {s:?}")).into()),
    }
}

fn state(s: State) -> &'static str {
    match s {
        State::Active => "active",
        State::Suspended => "suspended",
        State::Leaving => "leaving",
    }
}

fn purpose(p: Purpose) -> &'static str {
    match p {
        Purpose::Join => "join",
        Purpose::Address => "address",
        Purpose::Recovery => "recovery",
        Purpose::Emergency => "emergency",
    }
}

fn to_purpose(s: &str) -> Result<Purpose> {
    use Purpose::{Address, Emergency, Join, Recovery};
    let all = [Join, Address, Recovery, Emergency];
    let found = all.into_iter().find(|p| purpose(*p) == s);
    found.ok_or_else(|| std::io::Error::other(format!("unknown purpose {s:?}")).into())
}

fn account_email(a: &Data) -> Option<&str> {
    let mut all = a.emails.iter();
    all.find(|e| e.primary).map(|e| e.email.as_str())
}

fn method(s: &str) -> Result<Method> {
    use Method::{App, Emergency, Passkey, Password, Recovery, Upstream};
    let all = [Password, App, Recovery, Passkey, Upstream, Emergency];
    let found = all.into_iter().find(|m| m.word() == s);
    found.ok_or_else(|| std::io::Error::other(format!("unknown method {s:?}")).into())
}

fn attempt(t: TenantId, row: &PgRow) -> Result<Attempt> {
    let password_of: Option<Uuid> = row.try_get("password_of")?;
    let challenge: Option<String> = row.try_get("challenge")?;
    let for_what: Option<&str> = row.try_get("challenge_for")?;
    let act: Option<Vec<u8>> = row.try_get("act")?;
    Ok(Attempt {
        tenant: t,
        id: row.try_get("id")?,
        browser: row.try_get("browser")?,
        expires_at: row.try_get("expires_at")?,
        first: match password_of.zip(row.try_get("password_at")?) {
            Some((account, at)) => Some(First {
                account,
                at,
                link: row.try_get("password_link")?,
            }),
            None => None,
        },
        challenge: match challenge {
            None => None,
            Some(c) => Some(match for_what {
                Some("new") => Challenge::New(c),
                Some("upstream") => Challenge::Upstream(c),
                Some("newcomer") => Challenge::Newcomer(newcomer(&c)?),
                _ => Challenge::SignIn(c),
            }),
        },
        act: act
            .map(|what| {
                Ok::<_, Error>(Act {
                    what,
                    proved: row.try_get("act_proved")?,
                })
            })
            .transpose()?,
    })
}

fn newcomer(c: &str) -> Result<Vouched> {
    let (upstream, subject, shown, name, email): (String, _, _, _, _) = serde_json::from_str(c)?;
    Ok(Vouched {
        upstream: upstream.parse()?,
        subject,
        shown,
        name,
        email,
    })
}

fn act(a: Option<&Act>) -> (Option<&[u8]>, bool) {
    a.map_or((None, false), |a| (Some(&a.what), a.proved))
}

/// What `LIKE` finds a text with, wherever it stands.
fn anywhere(search: &str) -> String {
    let mut pattern = String::from("%");
    for c in search.to_lowercase().chars() {
        if "\\%_".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern + "%"
}

fn challenge(c: Option<&Challenge>) -> Result<(Option<&'static str>, Option<String>)> {
    let Some(c) = c else { return Ok((None, None)) };
    let (for_what, text) = match c {
        Challenge::SignIn(c) => ("sign_in", c.clone()),
        Challenge::New(c) => ("new", c.clone()),
        Challenge::Upstream(c) => ("upstream", c.clone()),
        Challenge::Newcomer(v) => {
            let id = v.upstream.to_string();
            let all = (id, &v.subject, &v.shown, &v.name, &v.email);
            ("newcomer", serde_json::to_string(&all)?)
        }
    };
    Ok((Some(for_what), Some(text)))
}

fn session(t: TenantId, row: &PgRow) -> Result<Session> {
    let methods: Vec<String> = row.try_get("methods")?;
    Ok(Session {
        tenant: t,
        id: row.try_get("id")?,
        account: row.try_get("account_id")?,
        token_hash: row.try_get("token")?,
        created_at: row.try_get("created_at")?,
        used_at: row.try_get("used_at")?,
        expires_at: row.try_get("expires_at")?,
        signed_in_at: row.try_get("signed_in_at")?,
        methods: methods.iter().map(|m| method(m)).collect::<Result<_>>()?,
        browser: row.try_get("browser")?,
        address: row.try_get("address")?,
        only_for: row.try_get("client_id")?,
    })
}

impl Store {
    async fn load(&self, tx: &mut Tx, id: Uuid) -> Result<Option<Account>> {
        let t = tx.tenant();
        let row = sqlx::query(
            "SELECT version, state, name, username, password, password_set_at, app_seed, app_added_at, \
                    app_step, recovery, is_admin, only_here, created_at, leaving_since, reset_at, reset_to, language, \
                    ARRAY(SELECT group_id FROM group_members m WHERE m.tenant_id = $1 AND m.account_id = $2 \
                          ORDER BY group_id) AS groups \
             FROM accounts WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t.0)
        .bind(id)
        .fetch_optional(tx.on())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let emails = sqlx::query(
            "SELECT id, email, confirmed_at, is_primary, mailed, recovery_until, \
                    ARRAY(SELECT client_id FROM program_addresses p \
                          WHERE p.tenant_id = $1 AND p.address_id = addresses.id ORDER BY client_id) AS programs \
             FROM addresses \
             WHERE tenant_id = $1 AND account_id = $2 ORDER BY id",
        )
        .bind(t.0)
        .bind(id)
        .fetch_all(tx.on())
        .await?;
        let emails = emails.iter().map(|e| {
            Ok(Email {
                id: e.try_get("id")?,
                email: e.try_get("email")?,
                confirmed_at: e.try_get("confirmed_at")?,
                primary: e.try_get("is_primary")?,
                mailed: e.try_get("mailed")?,
                programs: e.try_get("programs")?,
                recovery_until: e.try_get("recovery_until")?,
            })
        });
        let links = sqlx::query(
            "SELECT id, upstream_id, subject, shown, created_at FROM upstream_links \
             WHERE tenant_id = $1 AND account_id = $2 ORDER BY id",
        )
        .bind(t.0)
        .bind(id)
        .fetch_all(tx.on())
        .await?;
        let links = links.iter().map(|l| {
            Ok(Link {
                id: l.try_get("id")?,
                upstream: l.try_get("upstream_id")?,
                subject: l.try_get("subject")?,
                shown: l.try_get("shown")?,
                created_at: l.try_get("created_at")?,
            })
        });
        let passkeys = sqlx::query(
            "SELECT id, credential_id, credential::text AS credential, name, created_at, used_at \
             FROM passkeys WHERE tenant_id = $1 AND account_id = $2 ORDER BY id",
        )
        .bind(t.0)
        .bind(id)
        .fetch_all(tx.on())
        .await?;
        let passkeys = passkeys.iter().map(|p| {
            Ok(Passkey {
                id: p.try_get("id")?,
                credential_id: p.try_get("credential_id")?,
                credential: p.try_get("credential")?,
                name: p.try_get("name")?,
                created_at: p.try_get("created_at")?,
                used_at: p.try_get("used_at")?,
            })
        });
        let open = |what: &'static str, column: &str| {
            let sealed = row.try_get::<Option<Vec<u8>>, _>(column)?;
            let place = Place {
                tenant: t,
                what,
                row: id,
            };
            sealed.map(|s| self.keys.open(place, &s)).transpose()
        };
        let password = open(PASSWORD, "password")?
            .map(String::from_utf8)
            .transpose()?;
        let app = open(SEED, "app_seed")?.map(|seed| {
            Ok::<_, Error>(App {
                seed,
                added_at: row.try_get("app_added_at")?,
                last_step: row.try_get("app_step")?,
            })
        });
        let recovery = open(RECOVERY, "recovery")?.unwrap_or_default();
        Ok(Some(Account::restore(Data {
            tenant: t,
            id,
            version: row.try_get("version")?,
            state: to_state(row.try_get("state")?)?,
            name: row.try_get("name")?,
            username: row.try_get("username")?,
            language: row.try_get("language")?,
            groups: row.try_get("groups")?,
            emails: emails.collect::<Result<_>>()?,
            password,
            password_set_at: row.try_get("password_set_at")?,
            links: links.collect::<Result<_>>()?,
            passkeys: passkeys.collect::<Result<_>>()?,
            app: app.transpose()?,
            recovery: recovery.chunks(HASH).map(<[u8]>::to_vec).collect(),
            admin: row.try_get("is_admin")?,
            only_here: row.try_get("only_here")?,
            created_at: row.try_get("created_at")?,
            leaving_since: row.try_get("leaving_since")?,
            reset_at: row.try_get("reset_at")?,
            reset_to: row.try_get("reset_to")?,
        })))
    }

    fn read_mailed(&self, t: TenantId, row: &PgRow) -> Result<Mailed> {
        let mut m = Mailed {
            tenant: t,
            id: row.try_get("id")?,
            purpose: to_purpose(row.try_get("purpose")?)?,
            email: row.try_get("email")?,
            account: row.try_get("account_id")?,
            secret: Secret::Link(vec![]),
            network: row.try_get("network")?,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
        };
        let code: Option<Vec<u8>> = row.try_get("code")?;
        m.secret = match code {
            Some(sealed) => {
                let code = self.keys.open(code_place(&m), &sealed)?;
                Secret::Code(String::from_utf8(code)?)
            }
            None => Secret::Link(row.try_get("link")?),
        };
        Ok(m)
    }

    fn seal(&self, a: &Data, what: &'static str, plain: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
        let place = Place {
            tenant: a.tenant,
            what,
            row: a.id,
        };
        plain.map(|p| self.keys.seal(place, p)).transpose()
    }

    /// Writes an account over the version it had when it was loaded.
    async fn update(&self, tx: &mut Tx, a: &Data, loaded: i64) -> Result<()> {
        let app = a.app.as_ref();
        let recovery = a.recovery.concat();
        let recovery = Some(&recovery[..]).filter(|r| !r.is_empty());
        let saved = sqlx::query(
            "UPDATE accounts SET version = $4, state = $5, name = $6, password = $7, \
                                 password_set_at = $8, app_seed = $9, app_added_at = $10, \
                                 app_step = $11, recovery = $12, is_admin = $13, username = $14, \
                                 leaving_since = $15, reset_at = $16, reset_to = $17, only_here = $18, language = $19, \
                                 failures_in_a_row = CASE WHEN password_set_at IS DISTINCT FROM $8 THEN 0 \
                                                          ELSE failures_in_a_row END \
             WHERE tenant_id = $1 AND id = $2 AND version = $3",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(loaded)
        .bind(a.version)
        .bind(state(a.state))
        .bind(&a.name)
        .bind(self.seal(a, PASSWORD, a.password.as_ref().map(String::as_bytes))?)
        .bind(a.password_set_at)
        .bind(self.seal(a, SEED, app.map(|app| &app.seed[..]))?)
        .bind(app.map(|app| app.added_at))
        .bind(app.map(|app| app.last_step))
        .bind(self.seal(a, RECOVERY, recovery)?)
        .bind(a.admin)
        .bind(&a.username)
        .bind(a.leaving_since)
        .bind(a.reset_at)
        .bind(a.reset_to)
        .bind(a.only_here)
        .bind(&a.language)
        .execute(tx.on())
        .await?;
        if saved.rows_affected() == 0 {
            return Err(changed_meanwhile());
        }
        write_addresses(tx, a).await?;
        write_names(tx, a).await?;
        write_links(tx, a).await?;
        let ids: Vec<Uuid> = a.passkeys.iter().map(|p| p.id).collect();
        sqlx::query(
            "DELETE FROM passkeys WHERE tenant_id = $1 AND account_id = $2 AND id <> ALL ($3)",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(ids)
        .execute(tx.on())
        .await?;
        for p in &a.passkeys {
            let saved = sqlx::query(
                "INSERT INTO passkeys (tenant_id, id, account_id, credential_id, credential, name, \
                                       created_at, used_at) \
                 VALUES ($1, $2, $3, $4, $5::jsonb, $6, $7, $8) \
                 ON CONFLICT (tenant_id, id) DO UPDATE SET credential = $5::jsonb, name = $6, used_at = $8",
            )
            .bind(a.tenant.0)
            .bind(p.id)
            .bind(a.id)
            .bind(&p.credential_id)
            .bind(&p.credential)
            .bind(&p.name)
            .bind(p.created_at)
            .bind(p.used_at)
            .execute(tx.on())
            .await;
            match saved {
                Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
                    return Err(refusal(Kind::Exists, "this passkey is known already"));
                }
                saved => saved.map(drop)?,
            }
        }
        Ok(())
    }
}

/// Writes the addresses of an account; `Kind::Exists` if one belongs to
/// somebody else.
async fn write_addresses(tx: &mut Tx, a: &Data) -> Result<()> {
    let ids: Vec<Uuid> = a.emails.iter().map(|e| e.id).collect();
    let primary = a.emails.iter().find(|e| e.primary).map(|e| e.id);
    let mailed = a.emails.iter().find(|e| e.mailed).map(|e| e.id);
    sqlx::query(
        "DELETE FROM addresses WHERE tenant_id = $1 AND account_id = $2 AND id <> ALL ($3)",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(&ids)
    .execute(tx.on())
    .await?;
    // The old primary first: there is only one at any time. The same goes for
    // the one that mails go to.
    sqlx::query(
        "UPDATE addresses SET is_primary = is_primary AND id = $3, \
                              mailed = mailed AND id IS NOT DISTINCT FROM $4 \
         WHERE tenant_id = $1 AND account_id = $2 \
           AND (is_primary AND id <> $3 OR mailed AND id IS DISTINCT FROM $4)",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(primary)
    .bind(mailed)
    .execute(tx.on())
    .await?;
    for e in &a.emails {
        let written = sqlx::query(
            "INSERT INTO addresses AS e (tenant_id, id, account_id, email, confirmed_at, is_primary, \
                                         recovery_until, mailed) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (tenant_id, id) DO UPDATE SET is_primary = $6, recovery_until = $7, mailed = $8 \
             WHERE e.is_primary <> $6 OR e.recovery_until IS DISTINCT FROM $7 OR e.mailed <> $8",
        )
        .bind(a.tenant.0)
        .bind(e.id)
        .bind(a.id)
        .bind(&e.email)
        .bind(e.confirmed_at)
        .bind(e.primary)
        .bind(e.recovery_until)
        .bind(e.mailed)
        .execute(tx.on())
        .await;
        match written {
            Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
                return Err(taken(&e.email));
            }
            written => written.map(drop)?,
        }
    }
    let chosen = |e: &Email| {
        let own = e.programs.iter().cloned().map(|p| (e.id, p));
        own.collect::<Vec<_>>()
    };
    let (ids, programs): (Vec<Uuid>, Vec<String>) = a.emails.iter().flat_map(chosen).unzip();
    sqlx::query(
        "DELETE FROM program_addresses WHERE tenant_id = $1 AND account_id = $2 AND client_id <> ALL ($3)",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(&programs)
    .execute(tx.on())
    .await?;
    // A program that is gone meanwhile needs none.
    sqlx::query(
        "INSERT INTO program_addresses AS p (tenant_id, account_id, client_id, address_id) \
         SELECT $1, $2, c.id, u.address FROM unnest($3::uuid[], $4::text[]) AS u (address, client) \
         JOIN clients c ON c.tenant_id = $1 AND c.id = u.client \
         ON CONFLICT (tenant_id, account_id, client_id) DO UPDATE SET address_id = EXCLUDED.address_id \
         WHERE p.address_id <> EXCLUDED.address_id",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(&ids)
    .bind(&programs)
    .execute(tx.on())
    .await?;
    Ok(())
}

fn taken(email: &str) -> Error {
    let text = format!("there is already an account for {email}");
    refusal(Kind::Exists, text)
}

/// Writes under which name and in which groups others find an account.
async fn write_names(tx: &mut Tx, a: &Data) -> Result<()> {
    if let Some(username) = &a.username {
        let own = sqlx::query(
            "INSERT INTO usernames AS u (tenant_id, username, account_id) VALUES ($1, $2, $3) \
             ON CONFLICT (tenant_id, username) DO UPDATE SET account_id = u.account_id \
             WHERE u.account_id = $3",
        )
        .bind(a.tenant.0)
        .bind(username)
        .bind(a.id)
        .execute(tx.on())
        .await?;
        if own.rows_affected() == 0 {
            return Err(refusal(
                Kind::Exists,
                format!("{username} is or was somebody else's username"),
            ));
        }
    }
    sqlx::query(
        "DELETE FROM group_members WHERE tenant_id = $1 AND account_id = $2 AND group_id <> ALL ($3)",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(&a.groups)
    .execute(tx.on())
    .await?;
    let added = sqlx::query(
        "INSERT INTO group_members (tenant_id, group_id, account_id) \
         SELECT $1, unnest($3::uuid[]), $2 ON CONFLICT DO NOTHING",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(&a.groups)
    .execute(tx.on())
    .await;
    if_all_groups_exist(added)
}

/// Writes which accounts elsewhere open an account; `Kind::Exists` if one
/// opens somebody else's.
async fn write_links(tx: &mut Tx, a: &Data) -> Result<()> {
    let ids: Vec<Uuid> = a.links.iter().map(|l| l.id).collect();
    sqlx::query(
        "DELETE FROM upstream_links WHERE tenant_id = $1 AND account_id = $2 AND id <> ALL ($3)",
    )
    .bind(a.tenant.0)
    .bind(a.id)
    .bind(&ids)
    .execute(tx.on())
    .await?;
    for l in &a.links {
        let written = sqlx::query(
            "INSERT INTO upstream_links (tenant_id, id, upstream_id, subject, account_id, shown, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (tenant_id, id) DO NOTHING",
        )
        .bind(a.tenant.0)
        .bind(l.id)
        .bind(l.upstream)
        .bind(&l.subject)
        .bind(a.id)
        .bind(&l.shown)
        .bind(l.created_at)
        .execute(tx.on())
        .await;
        match written {
            Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
                let text = format!("{} opens another account here already", l.shown);
                return Err(refusal(Kind::Exists, text));
            }
            Err(sqlx::Error::Database(d)) if d.is_foreign_key_violation() => {
                return Err(refusal(
                    Kind::NotFound,
                    "nobody can sign in with this any more",
                ));
            }
            written => written.map(drop)?,
        }
    }
    Ok(())
}

fn if_all_groups_exist(added: sqlx::Result<PgQueryResult>) -> Result<()> {
    match added {
        Err(sqlx::Error::Database(d)) if d.is_foreign_key_violation() => {
            Err(refusal(Kind::NotFound, "one of these groups is gone"))
        }
        added => Ok(added.map(drop)?),
    }
}

fn code_place(m: &Mailed) -> Place {
    Place {
        tenant: m.tenant,
        what: CODE,
        row: m.id,
    }
}

#[async_trait]
impl account::Store for Store {
    async fn insert(&self, a: &Account, note: &Note) -> Result<()> {
        let a = a.data();
        let mut tx = self.db.tenant(a.tenant).await?;
        sqlx::query(
            "INSERT INTO accounts (tenant_id, id, version, state, name, password, password_set_at, \
                                   is_admin, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(a.version)
        .bind(state(a.state))
        .bind(&a.name)
        .bind(self.seal(a, PASSWORD, a.password.as_ref().map(String::as_bytes))?)
        .bind(a.password_set_at)
        .bind(a.admin)
        .bind(a.created_at)
        .execute(tx.on())
        .await?;
        write_addresses(&mut tx, a).await?;
        write_names(&mut tx, a).await?;
        write_links(&mut tx, a).await?;
        // Whoever has an account needs no invitation any more.
        sqlx::query("DELETE FROM invitations WHERE tenant_id = $1 AND email = $2")
            .bind(a.tenant.0)
            .bind(account_email(a))
            .execute(tx.on())
            .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn by_email(&self, t: TenantId, email: &str, browser: &[u8]) -> Result<Option<Found>> {
        let mut tx = self.db.tenant(t).await?;
        let found: Option<(Uuid, bool)> = sqlx::query_as(
            "SELECT a.account_id, EXISTS (SELECT FROM known_browsers k WHERE k.tenant_id = a.tenant_id \
                                          AND k.account_id = a.account_id AND k.browser = $3) \
             FROM addresses a WHERE a.tenant_id = $1 AND a.email = $2 AND a.confirmed_at IS NOT NULL",
        )
        .bind(t.0)
        .bind(email)
        .bind(browser)
        .fetch_optional(tx.on())
        .await?;
        let Some((id, knows_browser)) = found else {
            return Ok(None);
        };
        let account = self.load(&mut tx, id).await?;
        Ok(account.map(|account| Found {
            account,
            knows_browser,
        }))
    }

    async fn by_upstream(
        &self,
        t: TenantId,
        upstream: Uuid,
        subject: &str,
    ) -> Result<Option<Account>> {
        let mut tx = self.db.tenant(t).await?;
        let id: Option<Uuid> = sqlx::query_scalar(
            "SELECT account_id FROM upstream_links \
             WHERE tenant_id = $1 AND upstream_id = $2 AND subject = $3",
        )
        .bind(t.0)
        .bind(upstream)
        .bind(subject)
        .fetch_optional(tx.on())
        .await?;
        match id {
            Some(id) => self.load(&mut tx, id).await,
            None => Ok(None),
        }
    }

    async fn by_id(&self, t: TenantId, id: Uuid) -> Result<Option<Account>> {
        let mut tx = self.db.tenant(t).await?;
        self.load(&mut tx, id).await
    }

    async fn by_id_at(&self, t: TenantId, id: Uuid, browser: &[u8]) -> Result<Option<Found>> {
        let mut tx = self.db.tenant(t).await?;
        let knows_browser = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM known_browsers WHERE tenant_id = $1 AND account_id = $2 AND browser = $3)",
        )
        .bind(t.0)
        .bind(id)
        .bind(browser)
        .fetch_one(tx.on())
        .await?;
        let account = self.load(&mut tx, id).await?;
        Ok(account.map(|account| Found {
            account,
            knows_browser,
        }))
    }

    async fn follows_addresses(&self, who: Actor, program: &str) -> Result<Option<String>> {
        let mut tx = self.db.tenant(who.tenant).await?;
        let found = "SELECT name FROM clients WHERE tenant_id = $1 AND id = $2 AND follows_addresses($1, $2, $3)";
        let found = sqlx::query_scalar(found)
            .bind(who.tenant.0)
            .bind(program)
            .bind(who.id)
            .fetch_optional(tx.on())
            .await?;
        Ok(found)
    }

    async fn save(&self, a: &Account, ends: Ends, note: &Note) -> Result<()> {
        let a = a.data();
        let mut tx = self.db.tenant(a.tenant).await?;
        self.update(&mut tx, a, a.version - 1).await?;
        // After the row is locked: a sign-in that was faster is seen here, a
        // slower one finds the new version (FR-061).
        let keep = match ends {
            Ends::Nothing => None,
            Ends::All | Ends::Everything => Some(Uuid::nil()),
            Ends::AllBut(id) => Some(id),
        };
        if let Some(keep) = keep {
            sqlx::query(
                "DELETE FROM sessions WHERE tenant_id = $1 AND account_id = $2 AND id <> $3",
            )
            .bind(a.tenant.0)
            .bind(a.id)
            .bind(keep)
            .execute(tx.on())
            .await?;
            // Links that somebody else asked for and has read.
            sqlx::query(
                "DELETE FROM mail_codes WHERE tenant_id = $1 AND account_id = $2 AND purpose = 'recovery'",
            )
            .bind(a.tenant.0)
            .bind(a.id)
            .execute(tx.on())
            .await?;
        }
        if ends == Ends::Everything {
            sqlx::query("DELETE FROM agents WHERE tenant_id = $1 AND account_id = $2")
                .bind(a.tenant.0)
                .bind(a.id)
                .execute(tx.on())
                .await?;
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn people(&self, t: TenantId, search: &str, limit: i64) -> Result<Vec<Listed>> {
        let mut tx = self.db.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT a.id, a.name, a.username, a.state, a.is_admin, e.email, \
                    a.app_seed IS NOT NULL OR EXISTS (SELECT FROM passkeys p WHERE p.tenant_id = a.tenant_id \
                                                      AND p.account_id = a.id) AS protected, \
                    ARRAY(SELECT group_id FROM group_members m WHERE m.tenant_id = a.tenant_id \
                          AND m.account_id = a.id ORDER BY group_id) AS groups, \
                    (SELECT max(used_at) FROM sessions s WHERE s.tenant_id = a.tenant_id \
                     AND s.account_id = a.id) AS seen_at \
             FROM accounts a JOIN addresses e ON e.tenant_id = a.tenant_id AND e.account_id = a.id \
                                             AND e.is_primary \
             WHERE a.tenant_id = $1 AND (lower(a.name) LIKE $2 OR a.username LIKE $2 OR e.email LIKE $2) \
             ORDER BY lower(a.name), a.id LIMIT $3",
        )
        .bind(t.0)
        .bind(anywhere(search))
        .bind(limit)
        .fetch_all(tx.on())
        .await?;
        let listed = rows.iter().map(|row| {
            Ok(Listed {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                email: row.try_get("email")?,
                username: row.try_get("username")?,
                state: to_state(row.try_get("state")?)?,
                admin: row.try_get("is_admin")?,
                protected: row.try_get("protected")?,
                groups: row.try_get("groups")?,
                seen_at: row.try_get("seen_at")?,
            })
        });
        listed.collect()
    }

    async fn groups(&self, t: TenantId) -> Result<Vec<(Group, i64)>> {
        let mut tx = self.db.tenant(t).await?;
        let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
            "SELECT id, name, (SELECT count(*) FROM group_members m WHERE m.tenant_id = g.tenant_id \
                               AND m.group_id = g.id) \
             FROM groups g WHERE tenant_id = $1 ORDER BY lower(name)",
        )
        .bind(t.0)
        .fetch_all(tx.on())
        .await?;
        let groups = rows.into_iter();
        Ok(groups
            .map(|(id, name, n)| (Group { id, name }, n))
            .collect())
    }

    async fn save_group(&self, t: TenantId, g: &Group, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        let saved = sqlx::query(
            "INSERT INTO groups (tenant_id, id, name) VALUES ($1, $2, $3) \
             ON CONFLICT (tenant_id, id) DO UPDATE SET name = $3",
        )
        .bind(t.0)
        .bind(g.id)
        .bind(&g.name)
        .execute(tx.on())
        .await;
        match saved {
            Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
                let text = format!("there is already a group {}", g.name);
                return Err(refusal(Kind::Exists, text));
            }
            saved => saved.map(drop)?,
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn remove_group(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        // The members first: whoever is on the way into a program through this
        // group is there and gets ended, or comes after.
        sqlx::query(
            "SELECT FROM accounts WHERE tenant_id = $1 AND id IN (SELECT account_id FROM group_members \
             WHERE tenant_id = $1 AND group_id = $2) ORDER BY id FOR UPDATE",
        )
        .bind(t.0)
        .bind(id)
        .execute(tx.on())
        .await?;
        let gone = sqlx::query("DELETE FROM groups WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await?;
        if gone.rows_affected() == 0 {
            return Err(refusal(Kind::NotFound, "this group is gone already"));
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn photo(&self, t: TenantId, account: Uuid) -> Result<Option<Vec<u8>>> {
        let mut tx = self.db.tenant(t).await?;
        let found = "SELECT data FROM photos WHERE tenant_id = $1 AND account_id = $2";
        let found = sqlx::query_scalar(found).bind(t.0).bind(account);
        Ok(found.fetch_optional(tx.on()).await?)
    }

    async fn save_photo(&self, actor: Actor, data: Option<&[u8]>, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(actor.tenant).await?;
        // Nothing to keep if the account is gone meanwhile.
        let sql = match data {
            Some(_) => {
                "INSERT INTO photos (tenant_id, account_id, data) \
                 SELECT tenant_id, id, $3 FROM accounts WHERE tenant_id = $1 AND id = $2 \
                 ON CONFLICT (tenant_id, account_id) DO UPDATE SET data = excluded.data"
            }
            None => "DELETE FROM photos WHERE tenant_id = $1 AND account_id = $2 AND $3 IS NULL",
        };
        let done = sqlx::query(sql)
            .bind(actor.tenant.0)
            .bind(actor.id)
            .bind(data);
        if done.execute(tx.on()).await?.rows_affected() > 0 {
            tx.note(note).await?;
        }
        tx.commit().await
    }

    async fn with_a_date(&self, t: TenantId) -> Result<Vec<Uuid>> {
        let mut tx = self.db.tenant(t).await?;
        let found = sqlx::query_scalar(
            "SELECT id FROM accounts WHERE tenant_id = $1 AND (leaving_since IS NOT NULL OR reset_at IS NOT NULL)",
        );
        Ok(found.bind(t.0).fetch_all(tx.on()).await?)
    }

    async fn admins(&self, t: TenantId) -> Result<Vec<Uuid>> {
        let mut tx = self.db.tenant(t).await?;
        let found = sqlx::query_scalar(
            "SELECT id FROM accounts WHERE tenant_id = $1 AND is_admin AND state = 'active' ORDER BY id",
        );
        Ok(found.bind(t.0).fetch_all(tx.on()).await?)
    }

    async fn end_everything(&self, t: TenantId, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        for sql in [
            "DELETE FROM sessions WHERE tenant_id = $1",
            "DELETE FROM attempts WHERE tenant_id = $1",
        ] {
            sqlx::query(sql).bind(t.0).execute(tx.on()).await?;
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn remove(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        let gone = sqlx::query(
            "DELETE FROM accounts WHERE tenant_id = $1 AND id = $2 AND state = 'leaving'",
        )
        .bind(t.0)
        .bind(id)
        .execute(tx.on())
        .await?;
        if gone.rows_affected() == 0 {
            return Err(changed_meanwhile());
        }
        // Programs that name them later hear that they are gone.
        sqlx::query("INSERT INTO gone_accounts (tenant_id, account_id, at) VALUES ($1, $2, $3)")
            .bind(t.0)
            .bind(id)
            .bind(note.at)
            .execute(tx.on())
            .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn add_invitation(&self, i: &Invitation, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(i.tenant).await?;
        let there: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM addresses WHERE tenant_id = $1 AND email = $2 AND confirmed_at IS NOT NULL)",
        )
        .bind(i.tenant.0)
        .bind(&i.email)
        .fetch_one(tx.on())
        .await?;
        if there {
            return Err(taken(&i.email));
        }
        sqlx::query("DELETE FROM invitations WHERE tenant_id = $1 AND email = $2")
            .bind(i.tenant.0)
            .bind(&i.email)
            .execute(tx.on())
            .await?;
        sqlx::query(
            "INSERT INTO invitations (tenant_id, id, token, email, created_by, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(i.tenant.0)
        .bind(i.id)
        .bind(&i.token_hash)
        .bind(&i.email)
        .bind(i.created_by)
        .bind(i.created_at)
        .bind(i.expires_at)
        .execute(tx.on())
        .await?;
        let groups = sqlx::query(
            "INSERT INTO invitation_groups (tenant_id, invitation_id, group_id) \
             SELECT $1, $2, unnest($3::uuid[]) ON CONFLICT DO NOTHING",
        )
        .bind(i.tenant.0)
        .bind(i.id)
        .bind(&i.groups)
        .execute(tx.on())
        .await;
        if_all_groups_exist(groups)?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn invitations(&self, t: TenantId) -> Result<Vec<Invitation>> {
        let mut tx = self.db.tenant(t).await?;
        let rows = sqlx::query(
            "SELECT id, token, email, created_by, created_at, expires_at, \
                    ARRAY(SELECT group_id FROM invitation_groups g WHERE g.tenant_id = i.tenant_id \
                          AND g.invitation_id = i.id ORDER BY group_id) AS groups \
             FROM invitations i WHERE tenant_id = $1 ORDER BY created_at DESC, id",
        )
        .bind(t.0)
        .fetch_all(tx.on())
        .await?;
        let read = |row: &PgRow| {
            Ok(Invitation {
                tenant: t,
                id: row.try_get("id")?,
                token_hash: row.try_get("token")?,
                email: row.try_get("email")?,
                groups: row.try_get("groups")?,
                created_by: row.try_get("created_by")?,
                created_at: row.try_get("created_at")?,
                expires_at: row.try_get("expires_at")?,
            })
        };
        rows.iter().map(read).collect()
    }

    async fn remove_invitation(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        let gone = sqlx::query("DELETE FROM invitations WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await?;
        if gone.rows_affected() == 0 {
            return Err(refusal(Kind::NotFound, "this invitation is gone already"));
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn add_mailed(&self, m: &Mailed) -> Result<Asked> {
        let mut tx = self.db.tenant(m.tenant).await?;
        // One after the other, always in this order.
        for who in [&m.network, &m.email] {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!("mail {} {who}", m.tenant.0))
                .execute(tx.on())
                .await?;
        }
        let (code, link) = match &m.secret {
            Secret::Code(code) => (Some(self.keys.seal(code_place(m), code.as_bytes())?), None),
            Secret::Link(hash) => (None, Some(hash)),
        };
        sqlx::query(
            "INSERT INTO mail_codes (tenant_id, id, purpose, email, account_id, code, link, network, \
                                     created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(m.tenant.0)
        .bind(m.id)
        .bind(purpose(m.purpose))
        .bind(&m.email)
        .bind(m.account)
        .bind(code)
        .bind(link)
        .bind(&m.network)
        .bind(m.created_at)
        .bind(m.expires_at)
        .execute(tx.on())
        .await?;
        let (to_address, from_network) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM mail_codes WHERE tenant_id = $1 AND email = $2 AND created_at > $4 \
                                                 AND purpose = $5), \
                    (SELECT count(*) FROM mail_codes WHERE tenant_id = $1 AND network = $3 AND created_at > $4)",
        )
        .bind(m.tenant.0)
        .bind(&m.email)
        .bind(&m.network)
        .bind(m.created_at - MAIL_WINDOW)
        // Or a stranger who asks for ways back keeps somebody from joining.
        .bind(purpose(m.purpose))
        .fetch_one(tx.on())
        .await?;
        tx.commit().await?;
        Ok(Asked {
            to_address,
            from_network,
        })
    }

    async fn mailed(&self, t: TenantId, id: Uuid) -> Result<Option<Mailed>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM mail_codes WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| self.read_mailed(t, &row)).transpose()
    }

    async fn link(&self, t: TenantId, hash: &[u8]) -> Result<Option<Mailed>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM mail_codes WHERE tenant_id = $1 AND link = $2")
            .bind(t.0)
            .bind(hash)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| self.read_mailed(t, &row)).transpose()
    }

    async fn count_try(&self, t: TenantId, id: Uuid) -> Result<Option<i32>> {
        let mut tx = self.db.tenant(t).await?;
        let tries = sqlx::query_scalar(
            "UPDATE mail_codes SET tries = tries + 1 WHERE tenant_id = $1 AND id = $2 RETURNING tries",
        )
        .bind(t.0)
        .bind(id)
        .fetch_optional(tx.on())
        .await?;
        tx.commit().await?;
        Ok(tries)
    }

    async fn take_back_try(&self, t: TenantId, id: Uuid) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        sqlx::query("UPDATE mail_codes SET tries = tries - 1 WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await?;
        tx.commit().await
    }

    async fn drop_mailed(&self, t: TenantId, id: Uuid) -> Result<bool> {
        let mut tx = self.db.tenant(t).await?;
        let gone = sqlx::query("DELETE FROM mail_codes WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await?;
        tx.commit().await?;
        Ok(gone.rows_affected() == 1)
    }

    async fn unlock_password(&self, t: TenantId, account: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        let found = sqlx::query(
            "UPDATE accounts SET failures_in_a_row = 0 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t.0)
        .bind(account)
        .execute(tx.on())
        .await?;
        if found.rows_affected() == 0 {
            return Err(refusal(Kind::NotFound, "there is no such account"));
        }
        sqlx::query(
            "UPDATE known_browsers SET failures_in_a_row = 0 WHERE tenant_id = $1 AND account_id = $2",
        )
        .bind(t.0)
        .bind(account)
        .execute(tx.on())
        .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn begin_attempt(&self, a: &Attempt) -> Result<()> {
        let (for_what, challenge) = challenge(a.challenge.as_ref())?;
        let mut tx = self.db.tenant(a.tenant).await?;
        sqlx::query(
            "INSERT INTO attempts (tenant_id, id, browser, expires_at, challenge_for, challenge, act) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(&a.browser)
        .bind(a.expires_at)
        .bind(for_what)
        .bind(challenge)
        .bind(act(a.act.as_ref()).0)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn attempt(&self, t: TenantId, id: Uuid) -> Result<Option<Attempt>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM attempts WHERE tenant_id = $1 AND id = $2")
            .bind(t.0)
            .bind(id)
            .fetch_optional(tx.on())
            .await?;
        row.map(|row| attempt(t, &row)).transpose()
    }

    async fn save_attempt(&self, a: &Attempt) -> Result<()> {
        let (for_what, challenge) = challenge(a.challenge.as_ref())?;
        let (act, proved) = act(a.act.as_ref());
        let mut tx = self.db.tenant(a.tenant).await?;
        let saved = sqlx::query(
            "UPDATE attempts SET password_of = $3, password_at = $4, challenge_for = $5, challenge = $6, \
                                 act = $7, act_proved = $8, password_link = $9 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(a.tenant.0)
        .bind(a.id)
        .bind(a.first.map(|f| f.account))
        .bind(a.first.map(|f| f.at))
        .bind(for_what)
        .bind(challenge)
        .bind(act)
        .bind(proved)
        .bind(a.first.and_then(|f| f.link))
        .execute(tx.on())
        .await?;
        if saved.rows_affected() == 0 {
            return Err(changed_meanwhile());
        }
        tx.commit().await
    }

    async fn take_attempt(&self, t: TenantId, id: Uuid) -> Result<Option<Attempt>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query("DELETE FROM attempts WHERE tenant_id = $1 AND id = $2 RETURNING *")
            .bind(t.0)
            .bind(id)
            .fetch_optional(tx.on())
            .await?;
        tx.commit().await?;
        row.map(|row| attempt(t, &row)).transpose()
    }

    async fn count(&self, g: &Guess) -> Result<Tally> {
        let mut tx = self.db.tenant(g.tenant).await?;
        // One after the other, so that each sees the ones before it.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("guess {} {}", g.tenant.0, g.network))
            .execute(tx.on())
            .await?;
        let in_a_row = match (g.account, &g.known_browser) {
            (Some(account), Some(browser)) => {
                sqlx::query_scalar(
                    "UPDATE known_browsers SET failures_in_a_row = failures_in_a_row + 1 \
                     WHERE tenant_id = $1 AND account_id = $2 AND browser = $3 RETURNING failures_in_a_row",
                )
                .bind(g.tenant.0)
                .bind(account)
                .bind(browser)
                .fetch_optional(tx.on())
                .await?
            }
            (Some(account), None) => {
                sqlx::query_scalar(
                    "UPDATE accounts SET failures_in_a_row = failures_in_a_row + 1 \
                     WHERE tenant_id = $1 AND id = $2 RETURNING failures_in_a_row",
                )
                .bind(g.tenant.0)
                .bind(account)
                .fetch_optional(tx.on())
                .await?
            }
            (None, _) => None,
        };
        sqlx::query(
            "INSERT INTO failures (tenant_id, id, who, network, at, client_id) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(g.tenant.0)
        .bind(g.id)
        .bind(&g.who)
        .bind(&g.network)
        .bind(g.at)
        .bind(&g.program)
        .execute(tx.on())
        .await?;
        let (here, network, program) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM failures WHERE tenant_id = $1 AND who = $2 AND at > $3), \
                    (SELECT count(*) FROM failures WHERE tenant_id = $1 AND network = $4 AND at > $5 \
                       AND client_id IS NOT DISTINCT FROM $6), \
                    (SELECT count(*) FROM failures WHERE tenant_id = $1 AND client_id = $6 AND at > $7)",
        )
        .bind(g.tenant.0)
        .bind(&g.who)
        .bind(g.at - HERE_WINDOW)
        .bind(&g.network)
        .bind(g.at - NETWORK_WINDOW)
        .bind(&g.program)
        .bind(g.at - PROGRAM_WINDOW)
        .fetch_one(tx.on())
        .await?;
        tx.commit().await?;
        Ok(Tally {
            here,
            network,
            in_a_row: in_a_row.unwrap_or_default(),
            program,
        })
    }

    async fn take_back(&self, g: &Guess) -> Result<()> {
        let mut tx = self.db.tenant(g.tenant).await?;
        // The account first, as `finish` does, or the two could block each other.
        sqlx::query("SELECT FROM accounts WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
            .bind(g.tenant.0)
            .bind(g.account)
            .execute(tx.on())
            .await?;
        let there = sqlx::query("DELETE FROM failures WHERE tenant_id = $1 AND id = $2")
            .bind(g.tenant.0)
            .bind(g.id)
            .execute(tx.on())
            .await?;
        // Only once, and only what was counted.
        if let (1, Some(account)) = (there.rows_affected(), g.account) {
            let less = match &g.known_browser {
                Some(browser) => sqlx::query(
                    "UPDATE known_browsers SET failures_in_a_row = greatest(failures_in_a_row - 1, 0) \
                     WHERE tenant_id = $1 AND account_id = $2 AND browser = $3",
                )
                .bind(g.tenant.0)
                .bind(account)
                .bind(browser),
                None => sqlx::query(
                    "UPDATE accounts SET failures_in_a_row = greatest(failures_in_a_row - 1, 0) \
                     WHERE tenant_id = $1 AND id = $2",
                )
                .bind(g.tenant.0)
                .bind(account),
            };
            less.execute(tx.on()).await?;
        }
        tx.commit().await
    }

    async fn note(&self, t: TenantId, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn finish(&self, f: &Finish<'_>, note: &Note) -> Result<bool> {
        let (t, a) = (f.session.tenant, f.account.data());
        let mut tx = self.db.tenant(t).await?;
        if a.version != f.checked {
            self.update(&mut tx, a, f.checked).await?;
        }
        let same = sqlx::query(
            "UPDATE accounts SET failures_in_a_row = 0 WHERE tenant_id = $1 AND id = $2 AND version = $3",
        )
        .bind(t.0)
        .bind(a.id)
        .bind(a.version)
        .execute(tx.on())
        .await?;
        let open = match f.attempt {
            Some(attempt) => {
                let used = sqlx::query("DELETE FROM attempts WHERE tenant_id = $1 AND id = $2");
                let used = used.bind(t.0).bind(attempt.id).execute(tx.on());
                used.await?.rows_affected() == 1
            }
            None => true,
        };
        if same.rows_affected() != 1 || !open {
            return Err(changed_meanwhile());
        }
        let s = f.session;
        if let Some(token) = &f.replaces {
            sqlx::query("DELETE FROM sessions WHERE tenant_id = $1 AND token = $2 AND id <> $3")
                .bind(t.0)
                .bind(token)
                .bind(s.id)
                .execute(tx.on())
                .await?;
        }
        sqlx::query(
            "INSERT INTO sessions (tenant_id, id, account_id, token, created_at, used_at, expires_at, \
                                   signed_in_at, browser, address, methods, client_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (tenant_id, id) DO UPDATE \
             SET token = $4, used_at = $6, expires_at = $7, signed_in_at = $8, browser = $9, address = $10, \
                 methods = $11",
        )
        .bind(t.0)
        .bind(s.id)
        .bind(s.account)
        .bind(&s.token_hash)
        .bind(s.created_at)
        .bind(s.used_at)
        .bind(s.expires_at)
        .bind(s.signed_in_at)
        .bind(&s.browser)
        .bind(&s.address)
        .bind(s.methods.iter().map(|m| m.word()).collect::<Vec<_>>())
        .bind(&s.only_for)
        .execute(tx.on())
        .await?;
        // The answer is about the time before: a statement does not see what
        // it writes itself.
        let new = sqlx::query_scalar(
            "INSERT INTO known_browsers (tenant_id, account_id, browser, first_seen) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, account_id, browser) DO UPDATE SET failures_in_a_row = 0 \
             RETURNING (SELECT count(*) > 0 AND NOT coalesce(bool_or(browser = $3), false) \
                        FROM known_browsers WHERE tenant_id = $1 AND account_id = $2)",
        )
        .bind(t.0)
        .bind(s.account)
        .bind(f.browser)
        .bind(s.created_at)
        .fetch_one(tx.on())
        .await?;
        if let Some(guess) = f.guess {
            sqlx::query("DELETE FROM failures WHERE tenant_id = $1 AND who = $2")
                .bind(t.0)
                .bind(&guess.who)
                .execute(tx.on())
                .await?;
        }
        tx.note(note).await?;
        tx.commit().await?;
        Ok(new)
    }

    async fn by_token(&self, t: TenantId, token_hash: &[u8]) -> Result<Option<(Session, Account)>> {
        let mut tx = self.db.tenant(t).await?;
        let row = sqlx::query("SELECT * FROM sessions WHERE tenant_id = $1 AND token = $2")
            .bind(t.0)
            .bind(token_hash)
            .fetch_optional(tx.on())
            .await?;
        let Some(row) = row else { return Ok(None) };
        let session = session(t, &row)?;
        let account = self.load(&mut tx, session.account).await?;
        Ok(account.map(|a| (session, a)))
    }

    async fn used(&self, s: &Session) -> Result<()> {
        let mut tx = self.db.tenant(s.tenant).await?;
        sqlx::query(
            "UPDATE sessions SET used_at = $3, address = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(s.tenant.0)
        .bind(s.id)
        .bind(s.used_at)
        .bind(&s.address)
        .execute(tx.on())
        .await?;
        tx.commit().await
    }

    async fn sessions(&self, actor: Actor, now: Time) -> Result<Vec<Session>> {
        let mut tx = self.db.tenant(actor.tenant).await?;
        let rows = sqlx::query(
            "SELECT * FROM sessions WHERE tenant_id = $1 AND account_id = $2 \
             AND expires_at > $3 AND (used_at > $4 OR client_id IS NOT NULL) \
             ORDER BY used_at DESC, id DESC",
        )
        .bind(actor.tenant.0)
        .bind(actor.id)
        .bind(now)
        .bind(now - SESSION_UNUSED)
        .fetch_all(tx.on())
        .await?;
        rows.iter().map(|r| session(actor.tenant, r)).collect()
    }

    async fn end_session(&self, actor: Actor, id: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(actor.tenant).await?;
        let ended = sqlx::query(
            "DELETE FROM sessions WHERE tenant_id = $1 AND account_id = $2 AND id = $3",
        )
        .bind(actor.tenant.0)
        .bind(actor.id)
        .bind(id)
        .execute(tx.on())
        .await?;
        if ended.rows_affected() == 0 {
            return Err(refusal(Kind::NotFound, "this session has ended already"));
        }
        tx.note(note).await?;
        tx.commit().await
    }

    async fn end_others(&self, actor: Actor, keep: Uuid, note: &Note) -> Result<()> {
        let mut tx = self.db.tenant(actor.tenant).await?;
        sqlx::query("DELETE FROM sessions WHERE tenant_id = $1 AND account_id = $2 AND id <> $3")
            .bind(actor.tenant.0)
            .bind(actor.id)
            .bind(keep)
            .execute(tx.on())
            .await?;
        tx.note(note).await?;
        tx.commit().await
    }

    async fn tidy(&self, t: TenantId, now: Time) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        for (sql, before) in [
            (
                "DELETE FROM attempts WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM failures WHERE tenant_id = $1 AND at <= $2",
                now - NETWORK_WINDOW,
            ),
            (
                "DELETE FROM mail_codes WHERE tenant_id = $1 AND created_at <= $2",
                now - MAIL_WINDOW,
            ),
            (
                "DELETE FROM invitations WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM addresses WHERE tenant_id = $1 AND recovery_until <= $2",
                now,
            ),
            (
                "DELETE FROM sessions WHERE tenant_id = $1 AND expires_at <= $2",
                now,
            ),
            (
                "DELETE FROM sessions WHERE tenant_id = $1 AND used_at <= $2 AND client_id IS NULL",
                now - SESSION_UNUSED,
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
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use idp_core::account::{
        ATTEMPT_LENGTH, Allowed, Arrived, Client, Codes as _, Duties, Entered, IN_A_ROW, Letter,
        Moving, Newcomer, News, Offered, PROOF_LENGTH, Parts, Passkeys, Place, Post,
        RECOVERY_CODES, Reader, SESSION_LENGTH, Secrets, Service, SignedIn, Site, Store as _,
        Stranger, Upstreams, With,
    };
    use idp_core::kernel::{Duration, Origin};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::codes::Apps;
    use crate::db::testdb;

    const EMAIL: &str = "ada@example.test";
    const PASSWORD: &str = "first password";
    const LONG: &str = "horses eat 42 batteries";

    /// Passwords without the slow hash.
    struct Fast;

    #[async_trait]
    impl Secrets for Fast {
        async fn hash_password(&self, password: &str) -> Result<String> {
            Ok(format!("hash of {password}"))
        }
        async fn verify_password(&self, hash: &str, password: &str) -> Result<bool> {
            Ok(hash == format!("hash of {password}"))
        }
        async fn fits_foreign(&self, hash: &str, password: &str) -> Result<bool> {
            Ok(hash == format!("$old${password}"))
        }
        fn new_password(&self) -> String {
            PASSWORD.to_owned()
        }
        fn new_token(&self) -> String {
            Uuid::now_v7().to_string()
        }
        fn new_recovery_code(&self) -> String {
            crate::secrets::Argon::default().new_recovery_code()
        }
        fn new_mail_code(&self) -> String {
            crate::secrets::Argon::default().new_mail_code()
        }
        fn hash(&self, text: &str) -> Vec<u8> {
            Sha256::digest(text).to_vec()
        }
    }

    /// A device whose answers are `<account> <its name for the passkey>`. The
    /// real ones are in webui/tests/api/factors.test.ts.
    struct Device;

    impl Passkeys for Device {
        fn ask_new(&self, _: &Site, _: &Account) -> Result<(String, String)> {
            Ok(("be new".into(), "asked".into()))
        }
        fn read_new(
            &self,
            _: &Site,
            asked: &str,
            answer: &str,
        ) -> Result<Option<(Vec<u8>, String)>> {
            assert_eq!(asked, "asked");
            Ok(Some((answer.into(), "{\"uses\": 0}".into())))
        }
        fn ask(&self, _: &Site) -> Result<(String, String)> {
            Ok(("who?".into(), "asked".into()))
        }
        fn claimed(&self, answer: &str) -> Option<(Uuid, Vec<u8>)> {
            let (account, name) = answer.split_once(' ')?;
            Some((account.parse().ok()?, name.into()))
        }
        fn check(&self, _: &Site, asked: &str, _: &str, key: &Passkey) -> Result<Option<String>> {
            assert_eq!(asked, "asked");
            assert_eq!(key.credential, "{\"uses\": 0}");
            Ok(Some("{\"uses\": 1}".into()))
        }
    }

    /// Another service. Its codes are `<subject> <address> <speaks for it>`.
    /// The real answers are in webui/tests/api/upstream.test.ts.
    struct Elsewhere;

    const ELSEWHERE: Uuid = Uuid::from_u128(7);

    #[async_trait]
    impl Upstreams for Elsewhere {
        async fn all(&self, _: TenantId) -> Result<Vec<(Uuid, String)>> {
            Ok(vec![(ELSEWHERE, "Google".into())])
        }
        async fn ask(&self, _: &Site, _: Uuid, attempt: Uuid) -> Result<(String, String)> {
            Ok((attempt.to_string(), "asked".into()))
        }
        async fn read(&self, _: &Site, asked: &str, code: &str) -> Result<Vouched> {
            assert_eq!(asked, "asked");
            let [subject, email, certain] = code.split(' ').collect::<Vec<_>>()[..] else {
                panic!("{code}")
            };
            Ok(Vouched {
                upstream: ELSEWHERE,
                subject: subject.into(),
                shown: email.into(),
                name: "Somebody".into(),
                email: (certain == "true").then(|| email.into()),
            })
        }
    }

    /// Somebody who has a role that manages. What makes one is tested with the
    /// rights.
    struct Manages;

    const BOSS: &str = "boss@example.test";

    #[async_trait]
    impl Duties for Manages {
        async fn administrative(&self, _: TenantId, account: Uuid) -> Result<bool> {
            Ok(MANAGERS.lock().unwrap().contains(&account))
        }
    }

    static MANAGERS: Mutex<BTreeSet<Uuid>> = Mutex::new(BTreeSet::new());

    #[derive(Default)]
    struct Letters(
        Mutex<Vec<(String, News)>>,
        Mutex<Vec<(String, Letter)>>,
        /// The mail server is away.
        AtomicBool,
    );

    impl Letters {
        fn take(&self) -> Vec<News> {
            let letters = std::mem::take(&mut *self.0.lock().unwrap());
            letters.into_iter().map(|(_, news)| news).collect()
        }

        /// The code or the token of the last letter to somebody.
        fn last(&self, to: &str) -> String {
            let mut letters = self.1.lock().unwrap();
            let at = letters.iter().rposition(|(who, _)| who == to).unwrap();
            match letters.remove(at).1 {
                Letter::Code(code) => code,
                Letter::Invitation(link) | Letter::WayBack(link) => {
                    link.split_once('#').unwrap().1.to_owned()
                }
                Letter::NoWayBack(why) => panic!("{why}"),
            }
        }
    }

    #[async_trait]
    impl Post for Letters {
        async fn tell(&self, _: TenantId, to: Reader, news: News) {
            let to = match news.is_for_every_address() {
                true => to.everywhere(),
                false => vec![to.address],
            };
            let to = to.into_iter().map(|to| (to, news.clone()));
            self.0.lock().unwrap().extend(to);
        }
        async fn ready(&self) -> Result<()> {
            match self.2.load(Ordering::SeqCst) {
                true => Err(refusal(Kind::Precondition, "no mail")),
                false => Ok(()),
            }
        }
        async fn send(&self, _: &Site, to: &str, letter: Letter) -> Result<()> {
            self.1.lock().unwrap().push((to.to_owned(), letter));
            Ok(())
        }
    }

    fn token(entered: Entered) -> String {
        match entered {
            Entered::In(token) => token,
            Entered::Missing { .. } => panic!("the password is not enough"),
        }
    }

    fn now() -> Time {
        let t = Time::now_utc();
        t - Duration::nanoseconds(i64::from(t.nanosecond() % 1000))
    }

    /// The service on a database, as after a start.
    struct World {
        db: Db,
        keys: Arc<Keys>,
        letters: Arc<Letters>,
        service: Arc<Service>,
        store: Store,
    }

    impl World {
        async fn new(db: Db, keys: Arc<Keys>, secrets: Arc<dyn Secrets>) -> World {
            let store = || Store {
                db: db.clone(),
                keys: keys.clone(),
            };
            let letters = Arc::new(Letters::default());
            let service = Service::new(Parts {
                store: Arc::new(store()),
                secrets,
                passkeys: Arc::new(Device),
                upstreams: Arc::new(Elsewhere),
                codes: Arc::new(Apps),
                post: letters.clone(),
                duties: Arc::new(Manages),
                now,
                new_id: Uuid::now_v7,
            });
            World {
                service: Arc::new(service.await.unwrap()),
                store: store(),
                letters,
                db: db.clone(),
                keys: keys.clone(),
            }
        }

        async fn fast(db: Db) -> World {
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            World::new(db, Arc::new(keys), Arc::new(Fast)).await
        }

        async fn person(&self, t: TenantId, email: &str) -> Account {
            let me = Origin::command();
            let made = self.service.create(t, &me, email, "Ada", false).await;
            made.unwrap().0
        }

        async fn sign_in(&self, t: TenantId, password: &str, from: &Client) -> Result<String> {
            let (attempt, browser) = self.service.begin(t, None).await?;
            let who = (attempt.id, browser.as_deref().unwrap());
            let done = self
                .service
                .try_password(t, who, (EMAIL, password), None, from);
            done.await.map(token)
        }

        /// Lets people of the tenant sign in with the other service.
        async fn with_upstream(&self, t: TenantId) {
            let mut tx = self.db.tenant(t).await.unwrap();
            sqlx::query("INSERT INTO upstreams VALUES ($1, $2, 'https://a.test', 'id', '')")
                .bind(t.0)
                .bind(ELSEWHERE)
                .execute(tx.on())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Comes back from the other service with this code.
        async fn arrive(&self, site: &Site, code: &str, from: &Client) -> (Arrived, Uuid, String) {
            let (attempt, browser) = self.service.begin(site.tenant, None).await.unwrap();
            let (id, browser) = (attempt.id, browser.unwrap());
            let who = (id, &*browser);
            let s = &self.service;
            s.ask_upstream(site, who, ELSEWHERE).await.unwrap();
            let done = s.try_upstream(site, who, code, None, from).await.unwrap();
            let again = s.try_upstream(site, who, code, None, from).await;
            assert_eq!(
                kind(again),
                Some(Kind::Conflict),
                "one answer to a question"
            );
            (done, id, browser)
        }

        async fn link(&self, me: &SignedIn, site: &Site, code: &str, from: &Client) -> Result<()> {
            let question = self.service.ask_link(me, site, ELSEWHERE).await?;
            let answer = (question.parse()?, code);
            self.service.add_link(me, site, answer, from).await
        }

        /// Somebody signed in with the password, and their app.
        async fn with_app(&self, t: TenantId, from: &Client) -> (SignedIn, String, Vec<String>) {
            let id = self.person(t, EMAIL).await.data().id;
            let token = self.sign_in(t, PASSWORD, from).await.unwrap();
            let me = self.service.authenticate(t, &token, from).await.unwrap();
            let new = self.service.new_app(&me, &site(t)).unwrap();
            let now = code(&new.secret, now());
            let codes = self.service.add_app(&me, (&new.secret, &now), from).await;
            let me = self.service.authenticate(t, &token, from).await.unwrap();
            assert_eq!(me.account.data().id, id);
            (me, new.secret, codes.unwrap())
        }

        /// The password was right; what is missing comes next.
        async fn half_in(&self, t: TenantId, from: &Client) -> (Uuid, String) {
            let (attempt, browser) = self.service.begin(t, None).await.unwrap();
            let browser = browser.unwrap();
            let done =
                self.service
                    .try_password(t, (attempt.id, &browser), (EMAIL, PASSWORD), None, from);
            let missing = done.await.unwrap();
            assert!(matches!(missing, Entered::Missing { .. }), "{missing:?}");
            (attempt.id, browser)
        }

        async fn number(&self, t: TenantId, sql: &'static str) -> i64 {
            let mut tx = self.db.tenant(t).await.unwrap();
            sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
        }

        async fn run(&self, t: TenantId, sql: &'static str) {
            let mut tx = self.db.tenant(t).await.unwrap();
            sqlx::query(sql).execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
        }
    }

    fn site(tenant: TenantId) -> Site {
        Site {
            tenant,
            name: "Test".into(),
            origin: "https://id.test".into(),
            open_sign_up: true,
        }
    }

    /// What an app with this seed shows then.
    fn code(secret: &str, at: Time) -> String {
        let totp = totp_rs::Builder::new()
            .with_secret(Apps.seed(secret).unwrap())
            .build();
        let at = at.unix_timestamp().unsigned_abs();
        totp.unwrap().generate(at).to_string()
    }

    fn from(network: &str) -> Client {
        Client {
            address: network.into(),
            network: network.into(),
            browser: "Test".into(),
        }
    }

    fn kind<T>(r: Result<T>) -> Option<Kind> {
        r.err().and_then(|e| e.kind())
    }

    const WIKI: Place = Place {
        id: "wiki",
        name: "Wiki",
    };

    /// A tenant with two programs where passwords may be typed.
    async fn with_programs(w: &World, name: &str) -> TenantId {
        let t = testdb::tenant(&w.db, name).await;
        let mut tx = w.db.tenant(t).await.unwrap();
        for id in ["wiki", "photos"] {
            sqlx::query(
                "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                      algorithm, proof, pkce_optional, created_at) \
                 VALUES ($1, $2, 1, $2, '{}', '{}', true, 'ES256', 'secret', false, now())",
            )
            .bind(t.0)
            .bind(id)
            .execute(tx.on())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        t
    }

    /// T18: a program gets in who types there, and nobody of whom a stolen
    /// password would cost more than their own account.
    #[tokio::test]
    async fn typed_in_a_program() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, from) = (with_programs(&w, "a").await, from("n"));
            let type_it = async |email: &str, password: &str| {
                let typed = (email, password);
                w.service.type_password(t, WIKI, typed, &from).await
            };
            let ada = w.person(t, EMAIL).await.data().id;
            let me = type_it(" Ada@example.test ", PASSWORD)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(me.session.account, ada);
            assert_eq!(me.session.only_for.as_deref(), Some("wiki"));
            let listed = w.service.sessions(&me).await.unwrap();
            assert_eq!(
                listed,
                [me.session],
                "it is shown, and ended, like any other"
            );
            assert_eq!(w.letters.take(), [], "nothing to compare with yet");
            // It lasts as long as any, though nobody sees it used (the list).
            w.run(t, "UPDATE sessions SET used_at = now() - interval '20 days'").await;
            let me = type_it(EMAIL, PASSWORD).await.unwrap().unwrap();
            assert_eq!(w.service.sessions(&me).await.unwrap().len(), 2);
            assert_eq!(w.letters.take(), [], "the same network");
            // T18: somebody else with the password, in another place.
            let far = Client {
                browser: "Thief".into(),
                ..self::from("far")
            };
            let typed = (EMAIL, PASSWORD);
            let got = w.service.type_password(t, WIKI, typed, &far).await;
            assert!(got.unwrap().is_some());
            let told = w.letters.take();
            assert!(
                matches!(&told[..], [News::NewPlace { program, browser, .. }] if program == "Wiki" && browser == "Thief"),
                "{told:?}"
            );
            assert_eq!(w.number(t, "SELECT count(*) FROM failures").await, 0);

            // Wrong and unknown are the same.
            for (email, password) in [(EMAIL, "wrong"), ("bob@example.test", PASSWORD), ("", "")] {
                let e = type_it(email, password).await.unwrap_err();
                assert_eq!(e.to_string(), wrong_password().to_string());
            }

            // Whoever may not is told to come here, but only with the right one.
            let boss = w.person(t, BOSS).await.data().id;
            MANAGERS.lock().unwrap().insert(boss);
            let root = "root@example.test";
            let by = Origin::command();
            w.service.create(t, &by, root, "Root", true).await.unwrap();
            let token = w.sign_in(t, PASSWORD, &from).await.unwrap();
            let me = w.service.authenticate(t, &token, &from).await.unwrap();
            w.service.set_only_here(&me, true, &from).await.unwrap();
            for email in [BOSS, root, EMAIL] {
                assert_eq!(type_it(email, PASSWORD).await.unwrap(), None, "{email}");
                let wrong = type_it(email, "wrong").await;
                assert_eq!(kind(wrong), Some(Kind::Unauthenticated), "{email}");
            }
            let me = w.service.authenticate(t, &token, &from).await.unwrap();
            w.service.set_only_here(&me, false, &from).await.unwrap();
            assert!(type_it(EMAIL, PASSWORD).await.unwrap().is_some());
            // Protected: the password alone opens nothing.
            let me = w.service.authenticate(t, &token, &from).await.unwrap();
            let new = w.service.new_app(&me, &site(t)).unwrap();
            let now = code(&new.secret, now());
            let added = w.service.add_app(&me, (&new.secret, &now), &from).await;
            added.unwrap();
            assert_eq!(type_it(EMAIL, PASSWORD).await.unwrap(), None);

            // The program goes, and with it who typed there.
            let mut tx = w.db.tenant(t).await.unwrap();
            let gone = sqlx::query("DELETE FROM clients WHERE id = 'wiki'");
            gone.execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
            let left = "SELECT count(*) FROM sessions WHERE client_id IS NOT NULL";
            assert_eq!(w.number(t, left).await, 0);
        })
        .await;
    }

    fn wrong_password() -> Error {
        refusal(Kind::Unauthenticated, "e-mail or password is wrong")
    }

    /// T11, T19: whatever a program says about the browser, wrong passwords add
    /// up for the program. Then it gets no answer about any.
    #[tokio::test]
    async fn typing_pauses() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = with_programs(&w, "a").await;
            let by = Origin::command();
            w.service
                .create(t, &by, "root@example.test", "Root", true)
                .await
                .unwrap();
            w.person(t, EMAIL).await;
            for n in 0..100 {
                let (email, from) = (format!("{n}@example.test"), from(&n.to_string()));
                let typed = w.service.type_password(t, WIKI, (&email, "x"), &from).await;
                assert_eq!(kind(typed), Some(Kind::Unauthenticated), "{n}");
            }
            assert_eq!(w.letters.take(), [News::TypingPauses("Wiki".into())]);
            let from = from("elsewhere");
            for password in [PASSWORD, "wrong"] {
                let typed = w
                    .service
                    .type_password(t, WIKI, (EMAIL, password), &from)
                    .await;
                assert_eq!(typed.unwrap(), None, "not even whether it is right");
            }
            let photos = Place {
                id: "photos",
                name: "Photos",
            };
            let typed = w
                .service
                .type_password(t, photos, (EMAIL, PASSWORD), &from)
                .await;
            assert!(typed.unwrap().is_some(), "another program goes on");
            assert!(w.sign_in(t, PASSWORD, &from).await.is_ok());

            // Whoever goes on trying does not write to the administrators each time.
            w.letters.take();
            let one = "DELETE FROM failures WHERE id = (SELECT id FROM failures LIMIT 1)";
            for n in 0..3 {
                w.run(t, one).await;
                let typed = (&*format!("{n}@example.test"), "x");
                let typed = w.service.type_password(t, WIKI, typed, &from).await;
                assert_eq!(kind(typed), Some(Kind::Unauthenticated), "{n}");
            }
            assert_eq!(w.letters.take(), []);
        })
        .await;
    }

    /// T11, T19: a program that says that all of it comes from the network of
    /// somebody else uses up nobody's tries here.
    #[tokio::test]
    async fn a_program_that_lies_locks_nobody_out() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, home) = (with_programs(&w, "a").await, from("home"));
            w.person(t, EMAIL).await;
            for n in 0..100 {
                let who = if n < 11 {
                    EMAIL.to_owned()
                } else {
                    format!("{n}@example.test")
                };
                let typed = w.service.type_password(t, WIKI, (&who, "x"), &home).await;
                assert!(typed.is_err(), "{n}");
            }
            assert!(w.sign_in(t, PASSWORD, &home).await.is_ok());
        })
        .await;
    }

    #[tokio::test]
    async fn a_password_changed_in_a_program() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, from) = (with_programs(&w, "a").await, from("n"));
            let ada = w.person(t, EMAIL).await.data().id;
            let typed = async || {
                let typed = (EMAIL, PASSWORD);
                let me = w.service.type_password(t, WIKI, typed, &from).await;
                me.unwrap().unwrap().session.id
            };
            let (mine, _other) = (typed().await, typed().await);
            let change = async |current, new| {
                let passwords = (current, new);
                w.service
                    .change_password_there(t, WIKI, (ada, mine), passwords, &from)
                    .await
            };
            assert_eq!(
                kind(change("wrong", LONG).await),
                Some(Kind::Unauthenticated)
            );
            assert_eq!(kind(change(PASSWORD, "short").await), Some(Kind::Invalid));
            assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 2);
            assert!(change(PASSWORD, LONG).await.unwrap());
            assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 1);
            assert_eq!(w.letters.take(), [News::PasswordChangedIn("Wiki".into())]);
            assert!(w.sign_in(t, LONG, &from).await.is_ok());

            MANAGERS.lock().unwrap().insert(ada);
            assert!(
                !change(LONG, "another long one 42").await.unwrap(),
                "not from there"
            );
        })
        .await;
    }

    /// T25: an account moves in with a code to its address, and its password
    /// counts only if somebody knows it.
    #[tokio::test]
    async fn moving_in() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, from) = (with_programs(&w, "a").await, from("n"));
            let home = Site {
                open_sign_up: false,
                ..site(t)
            };
            let offered = |email, hash| Offered {
                program: WIKI,
                email,
                hash,
            };
            let ask = async |email: &str| {
                let who = Newcomer::Moving(email);
                let id = w.service.ask_to_join(&home, who, &from).await.unwrap();
                (id, w.letters.last(email))
            };
            let hash = Some("$old$short");
            let (id, code) = ask(EMAIL).await;
            let enter = async |offered, with| {
                let sent = (id, code.as_str());
                w.service
                    .move_in(&home, sent, offered, ("Ada", with), &from)
                    .await
            };
            let other = offered("bob@example.test", hash);
            assert_eq!(
                kind(enter(other, Moving::Same("short")).await),
                Some(Kind::Conflict)
            );
            let mine = || offered(EMAIL, hash);
            let wrong = enter(mine(), Moving::Same("wrong")).await;
            assert_eq!(kind(wrong), Some(Kind::Unauthenticated));
            let none = enter(offered(EMAIL, None), Moving::Same("short")).await;
            assert_eq!(kind(none), Some(Kind::Unauthenticated));
            assert_eq!(
                kind(enter(mine(), Moving::New("short")).await),
                Some(Kind::Invalid)
            );
            assert_eq!(w.number(t, "SELECT count(*) FROM accounts").await, 0);
            // An old password may be shorter than a new one has to be.
            let made = enter(mine(), Moving::Same("short")).await.unwrap();
            let a = w.service.by_id(t, made).await.unwrap().unwrap();
            assert_eq!(a.data().password.as_deref(), Some("hash of short"));
            assert!(w.sign_in(t, "short", &from).await.is_ok());

            let (id, code) = ask(EMAIL).await;
            let again = w.service.move_in(
                &home,
                (id, &code),
                mine(),
                ("Eve", Moving::New(LONG)),
                &from,
            );
            assert_eq!(kind(again.await), Some(Kind::Exists));
        })
        .await;
    }

    /// Who proves once more that it is them keeps the session, and with it the
    /// programs below it. Somebody else in the same browser does not.
    #[tokio::test]
    async fn signing_in_again_goes_on() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            w.person(t, EMAIL).await;
            w.person(t, "bob@example.test").await;
            let from = from("n");
            let enter = async |email, before: Option<&str>| {
                let (attempt, browser) = w.service.begin(t, None).await.unwrap();
                let who = (attempt.id, browser.as_deref().unwrap());
                let done = w
                    .service
                    .try_password(t, who, (email, PASSWORD), before, &from);
                let token = token(done.await.unwrap());
                let me = w.service.authenticate(t, &token, &from).await.unwrap();
                (token, me.session)
            };
            let (first, session) = enter(EMAIL, None).await;
            let (second, again) = enter(EMAIL, Some(&first)).await;
            assert_eq!(
                (again.id, again.created_at),
                (session.id, session.created_at)
            );
            assert!(again.signed_in_at > session.signed_in_at);
            let old = w.service.authenticate(t, &first, &from).await;
            assert_eq!(kind(old), Some(Kind::Unauthenticated), "a new token");

            let (_, bobs) = enter("bob@example.test", Some(&second)).await;
            assert_ne!(bobs.id, session.id);
            assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 1);
        })
        .await;
    }

    /// Whoever confirms an address first has it. There is nothing to take over:
    /// before that, neither an account nor an address was there (T9).
    #[tokio::test]
    async fn an_address_belongs_to_whoever_reads_it() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, here) = (testdb::tenant(&w.db, "a").await, from("n"));
            let (site, bob) = (site(t), "bob@example.test");
            let ada = w.person(t, EMAIL).await.data().id;
            let token = w.sign_in(t, PASSWORD, &here).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();

            // Ada types Bob's address, a stranger too; only Bob gets the codes.
            let hers = w.service.ask_address(&me, &site, bob, &here).await.unwrap();
            let her_code = w.letters.last(bob);
            let ask = async || {
                let who = Newcomer::Stranger(bob);
                let id = w.service.ask_to_join(&site, who, &here).await.unwrap();
                (id, w.letters.last(bob))
            };
            let (first, second) = (ask().await, ask().await);
            assert!(w.store.by_email(t, bob, &[]).await.unwrap().is_none());
            let join = async |(id, code): &(Uuid, String), password| {
                let new = ("Bob", With::Password(password));
                w.service.join(&site, Some((*id, code)), new, &here).await
            };
            let short = join(&first, "too short").await;
            assert_eq!(kind(short), Some(Kind::Invalid));
            let wrong = (first.0, second.1.clone());
            assert_eq!(kind(join(&wrong, LONG).await), Some(Kind::Invalid));
            join(&first, LONG).await.unwrap();
            assert_eq!(kind(join(&first, LONG).await), Some(Kind::Conflict), "once");
            assert_eq!(kind(join(&second, LONG).await), Some(Kind::Exists));
            let late = w.service.confirm_address(&me, (hers, &her_code), &here);
            assert_eq!(kind(late.await), Some(Kind::Exists));
            let found = w.store.by_email(t, bob, &[]).await.unwrap().unwrap();
            assert_ne!(found.account.data().id, ada);

            // Her code is for her account alone, and she keeps what was hers.
            let token = w.sign_in(t, PASSWORD, &here).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            let other = "ada@other.test";
            let id = w
                .service
                .ask_address(&me, &site, other, &here)
                .await
                .unwrap();
            let code = w.letters.last(other);
            let mut stranger = me.clone();
            stranger.session.account = found.account.data().id;
            let taken = w.service.confirm_address(&stranger, (id, &code), &here);
            assert_eq!(kind(taken.await), Some(Kind::NotFound));
            w.service
                .confirm_address(&me, (id, &code), &here)
                .await
                .unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            let id = me
                .account
                .data()
                .emails
                .iter()
                .find(|e| !e.primary)
                .unwrap()
                .id;

            // Her mails go where she wants them. That is a change every address
            // hears of; what happens every day is not.
            w.letters.take();
            w.service.set_mail_address(&me, id, &here).await.unwrap();
            let to = |w: &World| {
                let letters = std::mem::take(&mut *w.letters.0.lock().unwrap());
                letters.into_iter().map(|(to, _)| to).collect::<Vec<_>>()
            };
            assert_eq!(to(&w), [EMAIL, other]);
            w.sign_in(t, PASSWORD, &from("m")).await.unwrap();
            assert_eq!(to(&w), [other], "a new browser");
            let read = w.store.by_id(t, ada).await.unwrap().unwrap();
            assert_eq!((read.email(), &*read.reader().address), (EMAIL, other));

            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            w.service.set_primary_address(&me, id, &here).await.unwrap();
            let ada = w.store.by_id(t, ada).await.unwrap().unwrap();
            assert_eq!(ada.email(), other);
            assert!(!ada.data().emails.iter().any(|e| e.mailed));
        })
        .await;
    }

    /// US6: an account elsewhere opens only the one it was linked to from
    /// inside, and never one that happens to have the same address (T9).
    #[tokio::test]
    async fn a_link_and_no_address_opens_an_account() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, here) = (testdb::tenant(&w.db, "a").await, from("n"));
            let site = site(t);
            w.with_upstream(t).await;
            let hers = format!("g-ada {EMAIL} true");
            let ada = w.person(t, EMAIL).await.data().id;
            let token = w.sign_in(t, PASSWORD, &here).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();

            let (stranger, id, browser) = w.arrive(&site, &hers, &here).await;
            let expected = Stranger {
                name: "Somebody".into(),
                email: EMAIL.into(),
                certain: true,
                may_join: true,
            };
            assert_eq!(stranger, Arrived::Stranger(expected));
            let with = With::Upstream((id, &browser), None);
            let taken = w.service.join(&site, None, ("Eve", with), &here).await;
            assert_eq!(kind(taken), Some(Kind::Exists));

            // The question belongs to the session that asked it.
            let question = w.service.ask_link(&me, &site, ELSEWHERE).await.unwrap();
            let bob = w.person(t, "bob@example.test").await;
            let mut other = me.clone();
            other.session.token_hash = vec![1];
            other.account = bob.clone();
            let answer = (question.parse().unwrap(), &*hers);
            let stolen = w.service.add_link(&other, &site, answer, &here).await;
            assert_eq!(kind(stolen), Some(Kind::Conflict));

            w.letters.take();
            w.link(&me, &site, &hers, &here).await.unwrap();
            let news = format!("Google ({EMAIL})");
            assert_eq!(w.letters.take(), [News::Linked(news.clone())]);
            // Nobody else gets it any more.
            let mut other = me.clone();
            other.account = bob;
            let second = w.link(&other, &site, &hers, &here).await;
            assert_eq!(kind(second), Some(Kind::Exists));

            // It stands for the password; the app is asked as ever.
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            let secret = w.service.new_app(&me, &site).unwrap().secret;
            let first = code(&secret, now());
            let added = w.service.add_app(&me, (&secret, &first), &here).await;
            added.unwrap();
            let half = Arrived::Known(Entered::Missing {
                app: true,
                passkey: false,
            });
            let (got, id, browser) = w.arrive(&site, &hers, &here).await;
            assert_eq!(got, half);
            let who = (id, &*browser);
            let now = code(&secret, now() + Duration::seconds(30));
            let token = w.service.try_code(t, who, &now, None, &here).await.unwrap();
            let in_now = w.service.authenticate(t, &token, &here).await.unwrap();
            assert_eq!(in_now.session.account, ada);
            assert_eq!(in_now.session.methods, [Method::Upstream, Method::App]);

            // Unlinked in between: the half that was right is not any more.
            let (_, id, browser) = w.arrive(&site, &hers, &here).await;
            let link = in_now.account.data().links[0].id;
            w.letters.take();
            w.service.remove_link(&in_now, link, &here).await.unwrap();
            assert_eq!(w.letters.take(), [News::Unlinked(news)]);
            let late = w.service.try_code(t, (id, &browser), "123456", None, &here);
            assert_eq!(kind(late.await), Some(Kind::Conflict));
            let (gone, ..) = w.arrive(&site, &hers, &here).await;
            assert!(matches!(gone, Arrived::Stranger(_)));
        })
        .await;
    }

    /// FR-035: whom a service speaks for needs no code; who only says so, does.
    #[tokio::test]
    async fn an_account_is_opened_with_a_link() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, here) = (testdb::tenant(&w.db, "a").await, from("n"));
            let open = site(t);
            w.with_upstream(t).await;
            let shut = Site {
                open_sign_up: false,
                ..open.clone()
            };
            let may = |a: &Arrived| matches!(a, Arrived::Stranger(s) if s.may_join);

            let (uninvited, id, browser) = w.arrive(&shut, "g-1 eve@gmail.test true", &here).await;
            assert!(!may(&uninvited));
            let with = With::Upstream((id, &browser), None);
            let refused = w.service.join(&shut, None, ("Eve", with), &here).await;
            assert_eq!(kind(refused), Some(Kind::NotFound));

            let by = Origin::person(w.person(t, EMAIL).await.data().id, "");
            let grace = "grace@gmail.test";
            w.service.invite(&shut, &by, grace, vec![]).await.unwrap();
            let (invited, id, browser) = w.arrive(&shut, "g-2 grace@gmail.test true", &here).await;
            assert!(may(&invited));
            let with = With::Upstream((id, &browser), None);
            let joined = w.service.join(&shut, None, ("Grace", with), &here).await;
            let joined = joined.unwrap();
            assert_eq!(joined.email, grace);
            let token = joined.token.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            assert_eq!(me.session.methods, [Method::Upstream]);
            assert!(me.account.data().password.is_none());
            // The only way in stays.
            let last = w
                .service
                .remove_link(&me, me.account.data().links[0].id, &here);
            assert_eq!(kind(last.await), Some(Kind::Precondition));

            // An address that the service only passes on: a code goes there.
            let (_, id, browser) = w.arrive(&open, "g-3 eve@other.test false", &here).await;
            let with = With::Upstream((id, &browser), None);
            let without = w.service.join(&open, None, ("Eve", with), &here).await;
            assert_eq!(kind(without), Some(Kind::Conflict));
            let who = Newcomer::Stranger("eve@other.test");
            let sent = w.service.ask_to_join(&open, who, &here).await.unwrap();
            let code = w.letters.last("eve@other.test");
            let sent = Some((sent, &*code));
            let joined = w.service.join(&open, sent, ("Eve", with), &here).await;
            assert_eq!(joined.unwrap().email, "eve@other.test");
            let (known, ..) = w.arrive(&open, "g-3 new@other.test false", &here).await;
            assert!(matches!(known, Arrived::Known(Entered::In(_))));
        })
        .await;
    }

    /// While the mail server is away, people sign in as ever. What is worth
    /// nothing without a mail says so and leaves nothing behind.
    #[tokio::test]
    async fn without_mail_nothing_is_half_done() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, here) = (testdb::tenant(&w.db, "a").await, from("n"));
            let id = w.person(t, EMAIL).await.data().id;
            w.letters.2.store(true, Ordering::SeqCst);
            let token = w.sign_in(t, PASSWORD, &here).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            let (site, new) = (site(t), "new@example.test");
            let by = Origin::person(id, "");
            let (s, stranger) = (&w.service, Newcomer::Stranger(new));
            for refused in [
                s.invite(&site, &by, new, vec![]).await,
                s.ask_to_join(&site, stranger, &here).await.map(drop),
                s.ask_address(&me, &site, new, &here).await.map(drop),
                s.ask_way_back(&site, EMAIL, &here).await,
                // An address that nobody has gets the same answer.
                s.ask_way_back(&site, new, &here).await,
            ] {
                assert_eq!(kind(refused), Some(Kind::Precondition));
            }
            let left =
                "SELECT (SELECT count(*) FROM invitations) + (SELECT count(*) FROM mail_codes)";
            assert_eq!(w.number(t, left).await, 0);
        })
        .await;
    }

    /// A reset waits a day, an account that left 30, and mails are limited.
    #[tokio::test]
    async fn what_is_due_happens() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (t, here) = (testdb::tenant(&w.db, "a").await, from("n"));
            let by = Origin::command();
            let (me, ..) = w.with_app(t, &here).await;
            let id = me.session.account;
            w.service
                .plan_reset(t, &by, (id, me.account.data().version), EMAIL)
                .await
                .unwrap();
            w.service.tidy(t).await.unwrap();
            let load = async || w.store.by_id(t, id).await.unwrap();
            assert!(load().await.unwrap().protected(), "not yet");
            let move_back = async |sql: &'static str| {
                let mut tx = w.db.tenant(t).await.unwrap();
                sqlx::query(sql).execute(tx.on()).await.unwrap();
                tx.commit().await.unwrap();
            };
            w.letters.take();
            move_back("UPDATE accounts SET reset_at = reset_at - interval '1 day'").await;
            w.service.tidy(t).await.unwrap();
            assert_eq!(w.letters.take(), [News::Reset]);
            let a = load().await.unwrap();
            assert!(!a.protected() && a.data().password.is_none());
            assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 0);

            // The rest goes by mail; the sixth in an hour is refused.
            for n in 1..=6 {
                let asked = w.service.ask_way_back(&site(t), EMAIL, &here).await;
                assert_eq!(kind(asked), (n > 5).then_some(Kind::Exhausted), "{n}");
            }
            let link = w.letters.last(EMAIL);
            let back = async || {
                let with = (link.as_str(), "");
                w.service.come_back(t, with, LONG, &here).await
            };
            // That does not keep anybody from joining with the address.
            let stranger = Newcomer::Stranger(EMAIL);
            let joins = w.service.ask_to_join(&site(t), stranger, &here).await;
            assert_ne!(kind(joins.map(drop)), Some(Kind::Exhausted));
            let links = "SELECT count(*) FROM mail_codes WHERE purpose = 'recovery'";
            assert_eq!(w.number(t, links).await, 5);
            back().await.unwrap();
            assert_eq!(kind(back().await), Some(Kind::NotFound), "once");
            assert_eq!(w.number(t, links).await, 0, "nor any other link");
            w.sign_in(t, LONG, &here).await.unwrap();

            w.service.remove_person(t, &by, id).await.unwrap();
            assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 0);
            assert!(w.sign_in(t, LONG, &here).await.is_err());
            w.service.tidy(t).await.unwrap();
            assert!(load().await.is_some(), "it can be brought back");
            move_back("UPDATE accounts SET leaving_since = leaving_since - interval '30 days'")
                .await;
            w.service.tidy(t).await.unwrap();
            assert!(load().await.is_none());
            // Its entries stay.
            let purged = "SELECT count(*) FROM audit WHERE action = 'account.purge'";
            assert_eq!(w.number(t, purged).await, 1);
        })
        .await;
    }

    /// FR-002, T24: whoever holds the ids and tokens of one tenant finds and
    /// changes nothing with them in another.
    #[tokio::test]
    async fn everybody_can_be_signed_out() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (a, b) = (
                testdb::tenant(&w.db, "a").await,
                testdb::tenant(&w.db, "b").await,
            );
            let (home, s) = (from("1.1.1.1"), &w.service);
            let mut tokens = vec![];
            for t in [a, b] {
                w.person(t, EMAIL).await;
                tokens.push((t, w.sign_in(t, PASSWORD, &home).await.unwrap()));
            }
            s.end_everything(a, &Origin::command()).await.unwrap();
            let still = [
                s.authenticate(a, &tokens[0].1, &home).await.is_ok(),
                s.authenticate(b, &tokens[1].1, &home).await.is_ok(),
            ];
            assert_eq!(still, [false, true], "another tenant is not touched");
        })
        .await;
    }

    #[tokio::test]
    async fn an_open_window_keeps_nobody_signed_in() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "house").await;
            w.person(t, EMAIL).await;
            let here = from("here");
            let token = w.sign_in(t, PASSWORD, &here).await.unwrap();
            let recent = "SELECT count(*) FROM sessions WHERE used_at > now() - interval '1 day'";
            w.run(
                t,
                "UPDATE sessions SET used_at = now() - interval '13 days'",
            )
            .await;
            w.service.recognise(t, &token).await.unwrap();
            assert_eq!(w.number(t, recent).await, 0, "the page asked by itself");
            w.service.authenticate(t, &token, &here).await.unwrap();
            assert_eq!(w.number(t, recent).await, 1, "somebody is there");
            w.run(
                t,
                "UPDATE sessions SET used_at = now() - interval '15 days'",
            )
            .await;
            let late = w.service.recognise(t, &token).await;
            assert_eq!(kind(late), Some(Kind::Unauthenticated));
        })
        .await;
    }

    #[tokio::test]
    async fn no_method_reaches_into_another_tenant() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let (a, b) = (
                testdb::tenant(&w.db, "a").await,
                testdb::tenant(&w.db, "b").await,
            );
            let mut ada = w.person(a, EMAIL).await;
            let id = ada.data().id;
            let token = w.sign_in(a, PASSWORD, &from("n")).await.unwrap();
            let me = w.service.authenticate(a, &token, &from("n")).await.unwrap();
            let (attempt, _) = w.service.begin(a, Some("browser")).await.unwrap();
            let guess = |tenant| Guess {
                tenant,
                id: Uuid::now_v7(),
                who: b"who".into(),
                network: "n".into(),
                account: Some(id),
                known_browser: None,
                program: None,
                at: now(),
            };
            let in_a = guess(a);
            w.store.count(&in_a).await.unwrap();
            let note = Origin::command().note(now(), "test", "account", id);

            let of_a = "SELECT (SELECT sum(version + failures_in_a_row) FROM accounts)::bigint * 10000 \
                        + (SELECT count(*) FROM addresses) * 1000 + (SELECT count(*) FROM sessions) * 100 \
                        + (SELECT count(*) FROM attempts) * 10 + (SELECT count(*) FROM failures)";
            let before = w.number(a, of_a).await;

            let store = &w.store;
            let actor = Actor { tenant: b, id };
            let mut session = me.session.clone();
            session.tenant = b;
            session.used_at += Duration::HOUR;
            let mut done = BTreeSet::new();
            let mut tried = |method: &'static str| assert!(done.insert(method));

            tried("by_email");
            assert!(store.by_email(b, EMAIL, &[]).await.unwrap().is_none());
            tried("by_upstream");
            let link = store.by_upstream(b, ELSEWHERE, "g-ada").await;
            assert!(link.unwrap().is_none());
            tried("by_id");
            assert!(store.by_id(b, id).await.unwrap().is_none());
            tried("by_id_at");
            assert!(store.by_id_at(b, id, &[]).await.unwrap().is_none());
            tried("attempt");
            assert!(store.attempt(b, attempt.id).await.unwrap().is_none());
            tried("take_attempt");
            assert!(store.take_attempt(b, attempt.id).await.unwrap().is_none());
            tried("save_attempt");
            let mut other = attempt.clone();
            other.tenant = b;
            assert_eq!(kind(store.save_attempt(&other).await), Some(Kind::Conflict));
            tried("by_token");
            let found = store.by_token(b, &me.session.token_hash).await.unwrap();
            assert!(found.is_none());
            tried("sessions");
            assert!(store.sessions(actor, now()).await.unwrap().is_empty());
            tried("end_session");
            let ended = store.end_session(actor, me.session.id, &note).await;
            assert_eq!(kind(ended), Some(Kind::NotFound));
            tried("end_others");
            store.end_others(actor, Uuid::nil(), &note).await.unwrap();
            tried("used");
            store.used(&session).await.unwrap();
            tried("unlock_password");
            let unlocked = store.unlock_password(b, id, &note).await;
            assert_eq!(kind(unlocked), Some(Kind::NotFound));
            tried("follows_addresses");
            let follows = store.follows_addresses(actor, "wiki").await.unwrap();
            assert_eq!(follows, None);
            tried("save");
            ada.suspend().unwrap();
            let mut in_b = ada.data().clone();
            in_b.tenant = b;
            let saved = store.save(&Account::restore(in_b.clone()), Ends::All, &note).await;
            assert_eq!(kind(saved), Some(Kind::Conflict));
            tried("finish");
            let finish = Finish {
                attempt: Some(&attempt),
                browser: &attempt.browser,
                guess: Some(&in_a),
                checked: in_b.version,
                account: &Account::restore(in_b),
                session: &session,
                replaces: Some(me.session.token_hash.clone()),
            };
            assert_eq!(kind(store.finish(&finish, &note).await), Some(Kind::Conflict));
            let mine = w.service.add_group(a, &Origin::command(), "family").await.unwrap();
            tried("people");
            assert!(store.people(b, "", 9).await.unwrap().is_empty());
            tried("groups");
            assert!(store.groups(b).await.unwrap().is_empty());
            tried("remove_group");
            let removed = store.remove_group(b, mine.id, &note).await;
            assert_eq!(kind(removed), Some(Kind::NotFound));
            tried("save_group");
            let stolen = Group { name: "stolen".into(), ..mine.clone() };
            store.save_group(b, &stolen, &note).await.unwrap();
            assert_eq!(store.groups(a).await.unwrap(), [(mine, 0)]);
            tried("with_a_date");
            assert!(store.with_a_date(b).await.unwrap().is_empty());
            tried("admins");
            assert!(store.admins(b).await.unwrap().is_empty());
            tried("end_everything");
            store.end_everything(b, &note).await.unwrap();
            w.service.set_photo(&me, b"\xFF\xD8\xFF", &from("n")).await.unwrap();
            tried("save_photo");
            store.save_photo(actor, Some(b"other"), &note).await.unwrap();
            store.save_photo(actor, None, &note).await.unwrap();
            assert_eq!(w.service.photo(&me).await.unwrap().unwrap(), b"\xFF\xD8\xFF");
            tried("photo");
            assert_eq!(store.photo(b, id).await.unwrap(), None);
            tried("remove");
            assert_eq!(kind(store.remove(b, id, &note).await), Some(Kind::Conflict));
            let (site, by) = (site(a), Origin::person(id, ""));
            w.service.invite(&site, &by, "bob@example.test", vec![]).await.unwrap();
            let invited = store.invitations(a).await.unwrap().remove(0);
            tried("invitations");
            assert!(store.invitations(b).await.unwrap().is_empty());
            tried("remove_invitation");
            let removed = store.remove_invitation(b, invited.id, &note).await;
            assert_eq!(kind(removed), Some(Kind::NotFound));
            tried("add_invitation");
            let same = Invitation { tenant: b, groups: vec![], ..invited };
            store.add_invitation(&same, &note).await.unwrap();
            assert_eq!(store.invitations(a).await.unwrap().len(), 1);
            w.service.ask_way_back(&site, EMAIL, &from("n")).await.unwrap();
            let hash = Fast.hash(&w.letters.last(EMAIL));
            let sent = store.link(a, &hash).await.unwrap().unwrap();
            tried("link");
            assert!(store.link(b, &hash).await.unwrap().is_none());
            tried("mailed");
            assert!(store.mailed(b, sent.id).await.unwrap().is_none());
            tried("count_try");
            assert_eq!(store.count_try(b, sent.id).await.unwrap(), None);
            tried("take_back_try");
            store.take_back_try(b, sent.id).await.unwrap();
            assert_eq!(store.count_try(a, sent.id).await.unwrap(), Some(1));
            tried("drop_mailed");
            assert!(!store.drop_mailed(b, sent.id).await.unwrap());
            tried("add_mailed");
            let same = Mailed { tenant: b, account: None, ..sent };
            let asked = store.add_mailed(&same).await.unwrap();
            assert_eq!((asked.to_address, asked.from_network), (1, 1));
            tried("count");
            let tally = store.count(&guess(b)).await.unwrap();
            assert_eq!(tally, Tally { here: 1, network: 1, in_a_row: 0, program: 0 });
            tried("take_back");
            let same = Guess { tenant: b, ..in_a.clone() };
            store.take_back(&same).await.unwrap();
            tried("tidy");
            store.tidy(b, now() + Duration::days(99)).await.unwrap();
            // Another world may have the same address and the same browser.
            tried("insert");
            w.person(b, EMAIL).await;
            tried("begin_attempt");
            w.service.begin(b, Some("browser")).await.unwrap();
            tried("note");
            store.note(b, &note).await.unwrap();
            assert_eq!(w.number(b, "SELECT count(*) FROM accounts").await, 1);

            assert_eq!(w.number(a, of_a).await, before, "nothing of a has changed");

            let port = include_str!("../../../core/src/account/ports.rs");
            let port = port.split("pub trait Store").nth(1).unwrap();
            let port = port.split("\n}").next().unwrap();
            let methods = port.split("async fn ").skip(1);
            let methods: BTreeSet<_> = methods.map(|m| m.split('(').next().unwrap()).collect();
            assert!(methods.len() > 10);
            assert_eq!(methods, done, "try the new method here too");
        })
        .await;
    }

    /// FR-032.
    #[tokio::test]
    async fn ten_wrong_ones_from_one_place_survive_a_restart() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            w.person(t, EMAIL).await;
            for _ in 0..10 {
                let wrong = w.sign_in(t, "wrong", &from("here")).await;
                assert_eq!(kind(wrong), Some(Kind::Unauthenticated));
            }
            let w = World::new(w.db, w.keys, Arc::new(Fast)).await;
            let right = w.sign_in(t, PASSWORD, &from("here")).await;
            assert_eq!(kind(right), Some(Kind::Exhausted));
            // Trying on does not make the wait longer.
            assert_eq!(w.number(t, "SELECT count(*) FROM failures").await, 10);

            w.sign_in(t, PASSWORD, &from("elsewhere")).await.unwrap();
            let row = "SELECT failures_in_a_row FROM accounts";
            assert_eq!(w.number(t, row).await, 0);
            // It sets back its own place only.
            let right = w.sign_in(t, PASSWORD, &from("here")).await;
            assert_eq!(kind(right), Some(Kind::Exhausted));
        })
        .await;
    }

    /// FR-032: over all accounts, whether they exist or not.
    #[tokio::test]
    async fn a_hundred_wrong_ones_from_one_network() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            w.person(t, EMAIL).await;
            let (attempt, browser) = w.service.begin(t, None).await.unwrap();
            let who = (attempt.id, browser.as_deref().unwrap());
            let here = from("here");
            for n in 0..100 {
                let email = format!("{n}@example.test");
                let typed = (email.as_str(), "wrong");
                let wrong = w.service.try_password(t, who, typed, None, &here);
                assert_eq!(kind(wrong.await), Some(Kind::Unauthenticated), "{n}");
            }
            let right = w.sign_in(t, PASSWORD, &from("here")).await;
            assert_eq!(kind(right), Some(Kind::Exhausted));
            w.sign_in(t, PASSWORD, &from("elsewhere")).await.unwrap();
        })
        .await;
    }

    /// FR-032, T11: a password under attack stops counting, but its owner is
    /// not locked out.
    #[tokio::test]
    async fn a_hundred_wrong_ones_in_a_row() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            w.person(t, EMAIL).await;
            // The owner's browser.
            let (attempt, browser) = w.service.begin(t, None).await.unwrap();
            let browser = browser.unwrap();
            let right = (EMAIL, PASSWORD);
            let mine = from("home");
            let signed_in = w
                .service
                .try_password(t, (attempt.id, &browser), right, None, &mine);
            signed_in.await.unwrap();

            for n in 0..IN_A_ROW {
                assert!(w.letters.0.lock().unwrap().is_empty(), "too early: {n}");
                let wrong = w.sign_in(t, "wrong", &from(&n.to_string())).await;
                assert_eq!(kind(wrong), Some(Kind::Unauthenticated));
            }
            let rests = w.sign_in(t, PASSWORD, &from("x")).await.unwrap_err();
            let wrong = w.sign_in(t, "wrong", &from("y")).await.unwrap_err();
            assert_eq!(rests.to_string(), wrong.to_string());
            let letters = w.letters.0.lock().unwrap().clone();
            assert_eq!(
                letters,
                [(EMAIL.to_owned(), News::PasswordRests)],
                "one mail"
            );

            let who = w.service.find(t, EMAIL).await.unwrap().data().id;
            let me = Origin::command();
            w.service.unlock_password(t, &me, who).await.unwrap();
            let token = w.sign_in(t, PASSWORD, &from("x")).await.unwrap();
            let me = w.service.authenticate(t, &token, &from("x")).await;
            assert_eq!(me.unwrap().account.email(), EMAIL);

            // Again; now the owner comes with the browser it knows.
            for n in 0..=IN_A_ROW {
                let _ = w.sign_in(t, "wrong", &from(&format!("again {n}"))).await;
            }
            let rests = w.sign_in(t, PASSWORD, &from("z")).await;
            assert_eq!(kind(rests), Some(Kind::Unauthenticated));
            let (attempt, new) = w.service.begin(t, Some(&browser)).await.unwrap();
            assert_eq!(new, None);
            let who = (attempt.id, browser.as_str());
            w.service
                .try_password(t, who, right, None, &mine)
                .await
                .unwrap();
        })
        .await;
    }

    /// T10: no more guesses by sending them all at once.
    #[tokio::test]
    async fn eighty_at_once_are_ten() {
        testdb::with(async |db| {
            let w = Arc::new(World::fast(db).await);
            let t = testdb::tenant(&w.db, "a").await;
            w.person(t, EMAIL).await;
            let mut tries = tokio::task::JoinSet::new();
            for _ in 0..80 {
                let w = w.clone();
                tries.spawn(async move { kind(w.sign_in(t, "wrong", &from("here")).await) });
            }
            let answers = tries.join_all().await;
            let looked_at = answers
                .iter()
                .filter(|k| **k == Some(Kind::Unauthenticated));
            // Fewer if some counted while others had not taken theirs back.
            assert!((1..=10).contains(&looked_at.count()), "{answers:?}");
            let others = answers.iter().filter(|k| **k == Some(Kind::Exhausted));
            assert!(others.count() >= 70, "{answers:?}");
        })
        .await;
    }

    /// Groups, usernames and who is found.
    #[tokio::test]
    async fn people_and_groups() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let (s, me) = (&w.service, Origin::command());
            let ada = w.person(t, EMAIL).await.data().id;
            let bob = w.person(t, "bob_b@example.test").await.data().id;
            let read = async |id| (id, s.person(t, id).await.unwrap().data().version);

            let family = s.add_group(t, &me, " Family ").await.unwrap();
            let work = s.add_group(t, &me, "work").await.unwrap();
            let twice = s.add_group(t, &me, "FAMILY").await;
            assert_eq!(kind(twice), Some(Kind::Exists));
            let both = vec![work.id, family.id];
            s.set_groups(t, &me, read(ada).await, both).await.unwrap();
            s.set_groups(t, &me, read(bob).await, vec![family.id])
                .await
                .unwrap();
            s.rename_group(t, &me, family.id, "Home").await.unwrap();
            let groups = s.groups(t).await.unwrap();
            let groups: Vec<_> = groups.iter().map(|(g, n)| (g.name.as_str(), *n)).collect();
            assert_eq!(groups, [("Home", 2), ("work", 1)]);
            let gone = s
                .set_groups(t, &me, read(bob).await, vec![Uuid::now_v7()])
                .await;
            assert_eq!(kind(gone), Some(Kind::NotFound));
            s.remove_group(t, &me, family.id).await.unwrap();
            assert_eq!(s.person(t, ada).await.unwrap().data().groups, [work.id]);

            // A username is somebody's for ever, whatever they are called now.
            s.set_username(t, &me, read(ada).await, "ada")
                .await
                .unwrap();
            s.set_username(t, &me, read(ada).await, "ada.l")
                .await
                .unwrap();
            let taken = s.set_username(t, &me, read(bob).await, "ada").await;
            assert_eq!(kind(taken), Some(Kind::Exists));
            s.set_username(t, &me, read(ada).await, "ada")
                .await
                .unwrap();
            let late = s.set_username(t, &me, (ada, 1), "a").await;
            assert_eq!(kind(late), Some(Kind::Conflict));

            for (search, expected) in [("", 2), ("ADA", 2), ("bob_b", 1), ("b_b_b", 0), ("%", 0)] {
                let (found, more) = s.people(t, search).await.unwrap();
                assert_eq!((found.len(), more), (expected, false), "{search}");
            }
            let found = s.people(t, "bob").await.unwrap().0;
            assert!(found[0].id == bob && !found[0].protected && found[0].seen_at.is_none());
        })
        .await;
    }

    /// FR-022, T4: one proof is for one act of one session.
    #[tokio::test]
    async fn an_act_is_confirmed_for_itself() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let here = from("n");
            let (me, secret, recovery) = w.with_app(t, &here).await;
            assert_eq!(kind(w.service.admin(&me, &here)), Some(Kind::Forbidden));
            let who = (me.account.data().id, me.account.data().version);
            let by = Origin::command();
            w.service.set_admin(t, &by, who, true).await.unwrap();
            let (attempt, browser) = w.half_in(t, &here).await;
            let next = code(&secret, now() + Duration::seconds(30));
            let entered = w
                .service
                .try_code(t, (attempt, &browser), &next, None, &here);
            let session = entered.await.unwrap();
            let me = w.service.authenticate(t, &session, &here).await.unwrap();
            w.service.admin(&me, &here).unwrap();

            let ask =
                async |what: &str, number| w.service.admin_for(&me, what, number, &here).await;
            let Allowed::After(number) = ask("give bob the right", None).await.unwrap() else {
                panic!("without a proof");
            };
            // Asking is no proof, and a recovery code does not do.
            assert!(!matches!(
                ask("give bob the right", Some(number)).await,
                Ok(Allowed::Now(_))
            ));
            let with = async |code: &str| {
                w.service
                    .confirm_with_code(&me, (number, code), &here)
                    .await
            };
            assert!(with(&recovery[0]).await.is_err() && with("000000").await.is_err());
            assert!(with(&next).await.is_err(), "a code counts once");

            // Time goes by.
            let mut tx = w.db.tenant(t).await.unwrap();
            let forget = sqlx::query("UPDATE accounts SET app_step = 0");
            forget.execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
            let me = w.service.authenticate(t, &session, &here).await.unwrap();
            let Allowed::After(number) = ask("give bob the right", None).await.unwrap() else {
                panic!("without a proof");
            };
            let (own, code) = (Some(number), code(&secret, now()));
            let done = w.service.confirm_with_code(&me, (number, &code), &here);
            done.await.unwrap();
            let (one, two) = tokio::join!(
                ask("give bob the right", own),
                ask("give bob the right", own),
            );
            let allowed = [one.unwrap(), two.unwrap()];
            let allowed = allowed.iter().filter(|a| matches!(a, Allowed::Now(_)));
            assert_eq!(allowed.count(), 1, "one act for one proof");
        })
        .await;
    }

    /// FR-061: whoever is suspended has no session, however close it was.
    #[tokio::test]
    async fn suspending_beats_a_sign_in_under_way() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let ada = w.person(t, EMAIL).await.data().id;
            let (me, here) = (Origin::command(), from("here"));
            for _ in 0..25 {
                let (signed_in, suspended) = tokio::join!(
                    w.sign_in(t, PASSWORD, &here),
                    w.service.suspend(t, &me, ada),
                );
                suspended.unwrap();
                if let Ok(token) = signed_in {
                    let who = w.service.authenticate(t, &token, &here).await;
                    assert_eq!(kind(who), Some(Kind::Unauthenticated));
                }
                assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 0);
                // The owner may know why.
                let closed = w.sign_in(t, PASSWORD, &here).await;
                assert_eq!(kind(closed), Some(Kind::Precondition));
                w.service.resume(t, &me, ada).await.unwrap();
            }
            assert_eq!(w.number(t, "SELECT count(*) FROM failures").await, 0);
        })
        .await;
    }

    /// FR-071, T29.
    #[tokio::test]
    async fn no_password_hash_lies_open() {
        testdb::with(async |db| {
            let argon = Arc::new(crate::secrets::Argon::default());
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let w = World::new(db, keys, argon.clone()).await;
            let t = testdb::tenant(&w.db, "a").await;
            let made = w
                .service
                .create(t, &Origin::command(), EMAIL, "Ada", false)
                .await;
            let (_, password) = made.unwrap();
            w.person(t, "eve@example.test").await;
            w.sign_in(t, &password, &from("here")).await.unwrap();
            let open = "SELECT count(*) FROM accounts WHERE position('argon2'::bytea IN password) > 0 \
                        OR password IS NULL";
            assert_eq!(w.number(t, open).await, 0);

            // Somebody who writes into the database puts the hash of a
            // password they know into the account of another.
            let mut tx = w.db.tenant(t).await.unwrap();
            let sql = "UPDATE accounts SET password = (SELECT password FROM accounts a JOIN addresses e \
                       ON e.account_id = a.id WHERE e.email <> $1)";
            sqlx::query(sql).bind(EMAIL).execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
            let moved = w.sign_in(t, &password, &from("here")).await.unwrap_err();
            assert_eq!(moved.kind(), None, "{moved}");
        })
        .await;
    }

    /// Constitution, V: what happened and the note of it are one.
    #[tokio::test]
    async fn without_its_note_nothing_happens() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let mut ada = w.person(t, EMAIL).await;
            let token = w.sign_in(t, PASSWORD, &from("n")).await.unwrap();
            let me = w.service.authenticate(t, &token, &from("n")).await.unwrap();
            let (attempt, _) = w.service.begin(t, None).await.unwrap();
            let state = "SELECT (SELECT sum(version) FROM accounts)::bigint * 1000 \
                         + (SELECT count(*) FROM sessions) * 100 + (SELECT count(*) FROM attempts) * 10 \
                         + (SELECT count(*) FROM audit)";
            let before = w.number(t, state).await;

            // PostgreSQL takes no zero in a text.
            let mut bad = Origin::command().note(now(), "test", "x", Uuid::nil());
            bad.before = Some("\0".into());
            let guess = Guess {
                tenant: t,
                id: Uuid::now_v7(),
                who: vec![],
                network: String::new(),
                account: Some(ada.data().id),
                known_browser: None,
                program: None,
                at: now(),
            };
            let mut session = me.session.clone();
            (session.id, session.token_hash) = (Uuid::now_v7(), b"new".into());
            let finish = Finish {
                attempt: Some(&attempt),
                browser: &attempt.browser,
                guess: Some(&guess),
                checked: ada.data().version,
                account: &ada.clone(),
                session: &session,
                replaces: Some(me.session.token_hash.clone()),
            };
            let (s, actor) = (&w.store, me.actor());
            let mut other = ada.data().clone();
            (other.id, other.emails) = (Uuid::now_v7(), vec![]);
            ada.suspend().unwrap();
            let group = w.service.add_group(t, &Origin::command(), "family").await.unwrap();
            let before = before + 1;
            for (name, done) in [
                ("insert", s.insert(&Account::restore(other), &bad).await),
                ("save", s.save(&ada, Ends::All, &bad).await),
                ("finish", s.finish(&finish, &bad).await.map(drop)),
                ("end", s.end_session(actor, me.session.id, &bad).await),
                ("others", s.end_others(actor, Uuid::nil(), &bad).await),
                ("unlock", s.unlock_password(t, actor.id, &bad).await),
                ("group", s.save_group(t, &group, &bad).await),
                ("no group", s.remove_group(t, group.id, &bad).await),
                ("note", s.note(t, &bad).await),
            ] {
                assert!(done.is_err(), "{name}");
                assert_eq!(w.number(t, state).await, before, "{name}");
            }
            assert_eq!(w.number(t, "SELECT count(*) FROM groups").await, 1);
        })
        .await;
    }

    #[tokio::test]
    async fn sessions_and_changes() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let ada = w.person(t, EMAIL).await;
            let me = Origin::command();
            let twin = w.service.create(t, &me, "ADA@example.test", "Twin", false);
            assert_eq!(kind(twin.await), Some(Kind::Exists));

            let (a, b) = (from("a"), from("b"));
            let token = w.sign_in(t, PASSWORD, &a).await.unwrap();
            let me = w.service.authenticate(t, &token, &a).await.unwrap();
            let other = w.sign_in(t, PASSWORD, &b).await.unwrap();
            let there = w.service.authenticate(t, &other, &b).await.unwrap();
            assert_eq!(me.account, ada, "what was saved is what was read");
            let list = w.service.sessions(&me).await.unwrap();
            assert_eq!(list, [there.session.clone(), me.session.clone()]);

            // The second of two changes that began together is refused.
            let new = "seven quiet lamps";
            w.service.set_password(&me, new, &a).await.unwrap();
            let late = w.service.set_password(&there, new, &b).await;
            assert_eq!(kind(late), Some(Kind::Conflict));
            let left = w.service.sessions(&me).await.unwrap();
            assert_eq!(left, std::slice::from_ref(&me.session));
            let gone = w.service.authenticate(t, &other, &b).await;
            assert_eq!(kind(gone), Some(Kind::Unauthenticated));

            // Signing in again replaces the session of the browser.
            let (attempt, browser) = w.service.begin(t, None).await.unwrap();
            let who = (attempt.id, browser.as_deref().unwrap());
            let again = w
                .service
                .try_password(t, who, (EMAIL, new), Some(&token), &a);
            let again = self::token(again.await.unwrap());
            assert!(w.service.authenticate(t, &token, &a).await.is_err());
            // An attempt is good for one session.
            let twice = w.service.try_password(t, who, (EMAIL, new), None, &a).await;
            assert_eq!(kind(twice), Some(Kind::Conflict));

            w.service.sign_out(t, &again, &a).await.unwrap();
            w.service.sign_out(t, &again, &a).await.unwrap();
            assert_eq!(w.number(t, "SELECT count(*) FROM sessions").await, 0);
        })
        .await;
    }

    #[tokio::test]
    async fn what_is_over_is_dropped() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            w.person(t, EMAIL).await;
            let left = "SELECT (SELECT count(*) FROM sessions) * 100 + (SELECT count(*) FROM failures) * 10 \
                        + (SELECT count(*) FROM attempts)";
            w.sign_in(t, PASSWORD, &from("a")).await.unwrap();
            let _ = w.sign_in(t, "wrong", &from("b")).await;
            let minute = Duration::MINUTE;
            for (later, expected) in [
                (Duration::ZERO, 111),
                (ATTEMPT_LENGTH - minute, 111),
                (ATTEMPT_LENGTH + minute, 110),
                (NETWORK_WINDOW + minute, 100),
                (SESSION_UNUSED - minute, 100),
                (SESSION_UNUSED + minute, 0),
            ] {
                w.store.tidy(t, now() + later).await.unwrap();
                assert_eq!(w.number(t, left).await, expected, "after {later}");
            }

            // Used until the end, it ends all the same.
            let token = w.sign_in(t, PASSWORD, &from("a")).await.unwrap();
            let me = w.service.authenticate(t, &token, &from("a")).await.unwrap();
            let mut session = me.session;
            session.used_at += SESSION_LENGTH;
            w.store.used(&session).await.unwrap();
            w.store.tidy(t, session.expires_at - minute).await.unwrap();
            assert_eq!(w.number(t, left).await, 100);
            w.store.tidy(t, session.expires_at).await.unwrap();
            assert_eq!(w.number(t, left).await, 0);
        })
        .await;
    }

    /// US2.2, US2.7, FR-016, FR-030: the password alone opens nothing, and a
    /// code counts once.
    #[tokio::test]
    async fn a_code_after_the_password() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let here = from("here");
            let (me, secret, codes) = w.with_app(t, &here).await;
            assert_eq!(codes.len(), RECOVERY_CODES);
            assert_eq!(w.letters.take(), [News::AppAdded]);
            assert!(!me.account.data().recovery.is_empty() && me.account.protected());

            let try_code = async |(attempt, browser): &(Uuid, String), code: &str| {
                let who = (*attempt, browser.as_str());
                w.service.try_code(t, who, code, None, &here).await
            };
            // The step before cannot be left out.
            let (attempt, browser) = w.service.begin(t, None).await.unwrap();
            let next = code(&secret, now() + Duration::seconds(30));
            let early = try_code(&(attempt.id, browser.unwrap()), &next).await;
            assert_eq!(kind(early), Some(Kind::Precondition));

            let who = w.half_in(t, &here).await;
            assert_eq!(
                w.number(t, "SELECT count(*) FROM sessions").await,
                1,
                "mine"
            );
            let used = try_code(&who, &code(&secret, now())).await;
            assert_eq!(kind(used), Some(Kind::Unauthenticated), "it added the app");
            let token = try_code(&who, &next).await.unwrap();
            let in_now = w.service.authenticate(t, &token, &here).await.unwrap();
            assert_eq!(in_now.session.methods, [Method::Password, Method::App]);
            let who = w.half_in(t, &here).await;
            let twice = try_code(&who, &next).await;
            assert_eq!(kind(twice), Some(Kind::Unauthenticated));

            // Two at once with the same code for the drawer: one gets in.
            let other = w.half_in(t, &here).await;
            let (a, b) = tokio::join!(try_code(&who, &codes[0]), try_code(&other, &codes[0]));
            assert_eq!(u8::from(a.is_ok()) + u8::from(b.is_ok()), 1, "{a:?} {b:?}");
            let left = RECOVERY_CODES - 1;
            // Besides the mails about new browsers.
            assert_eq!(w.letters.take().last(), Some(&News::RecoveryCodeUsed(left)));

            // A password that was right counts no more once there is a new one.
            let who = w.half_in(t, &here).await;
            let spelled = codes[1].to_uppercase();
            let new = "seven quiet lamps";
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            w.service.set_password(&me, new, &here).await.unwrap();
            let late = try_code(&who, &spelled).await;
            assert_eq!(kind(late), Some(Kind::Conflict));
        })
        .await;
    }

    /// FR-032, T11: a right password does not set the count back, so its thief
    /// cannot try codes without end. The passkey goes on working.
    #[tokio::test]
    async fn wrong_codes_let_the_password_rest_too() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let here = from("here");
            let (me, _, codes) = w.with_app(t, &here).await;
            let mut tx = w.db.tenant(t).await.unwrap();
            let fresh = "UPDATE sessions SET methods = '{password,app}'";
            sqlx::query(fresh).execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
            let token = w.service.sessions(&me).await.unwrap();
            let me = SignedIn {
                session: token[0].clone(),
                ..me
            };
            let (question, _) = w.service.ask_new_passkey(&me, &site(t)).await.unwrap();
            let id = me.account.data().id;
            let (at, answer) = (site(t), (question, "phone"));
            let added = w.service.add_passkey(&me, &at, answer, " Phone ", &here);
            assert!(added.await.unwrap().is_empty(), "there are codes already");
            assert_eq!(w.letters.take()[1..], [News::PasskeyAdded("Phone".into())]);

            for n in 0..IN_A_ROW {
                let there = from(&n.to_string());
                let (attempt, browser) = w.half_in(t, &there).await;
                let who = (attempt, browser.as_str());
                let wrong = w.service.try_code(t, who, "000000", None, &there).await;
                assert_eq!(kind(wrong), Some(Kind::Unauthenticated), "{n}");
            }
            assert_eq!(w.letters.take(), [News::PasswordRests]);
            let rests = w.sign_in(t, PASSWORD, &from("x")).await;
            assert_eq!(kind(rests), Some(Kind::Unauthenticated));

            let (attempt, browser) = w.service.begin(t, None).await.unwrap();
            let who = (attempt.id, browser.as_deref().unwrap());
            let answer = |a: &str| (site(t), a.to_owned());
            let touch = async |(site, answer): (Site, String)| {
                let done = w.service.try_passkey(t, who, (&site, &answer), None, &here);
                done.await
            };
            let unasked = touch(answer(&format!("{id} phone"))).await;
            assert_eq!(kind(unasked), Some(Kind::Conflict));
            w.service.ask_passkey(t, who, &site(t)).await.unwrap();
            let other = Uuid::now_v7();
            for no in [format!("{id} tablet"), format!("{other} phone"), "?".into()] {
                let unknown = touch(answer(&no)).await;
                assert_eq!(kind(unknown), Some(Kind::Unauthenticated), "{no}");
            }
            let token = touch(answer(&format!("{id} phone"))).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            assert_eq!(me.session.methods, [Method::Passkey]);
            let key = &me.account.data().passkeys[0];
            assert!(key.used_at.is_some() && key.credential.contains('1'));
            // The password works again, and so do the codes.
            let x = from("x");
            let (attempt, browser) = w.half_in(t, &x).await;
            let who = (attempt, browser.as_str());
            let done = w.service.try_code(t, who, &codes[0], None, &x);
            done.await.unwrap();
        })
        .await;
    }

    /// US2.5, FR-018: what matters needs a proof that is fresh and as strong
    /// as the account can. A code is enough to renew it.
    #[tokio::test]
    async fn once_more_for_what_matters() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let here = from("here");
            let (me, secret, codes) = w.with_app(t, &here).await;
            let unproven = |me: SignedIn| {
                let w = &w;
                let here = &here;
                async move {
                    let s = &w.service;
                    let id = Uuid::nil();
                    [
                        kind(s.set_password(&me, "seven quiet lamps", here).await),
                        kind(s.remove_password(&me, here).await),
                        kind(s.ask_new_passkey(&me, &site(t)).await),
                        kind(s.add_passkey(&me, &site(t), (id, ""), "", here).await),
                        kind(s.remove_passkey(&me, id, here).await),
                        kind(s.new_app(&me, &site(t))),
                        kind(s.add_app(&me, ("", ""), here).await),
                        kind(s.remove_app(&me, here).await),
                        kind(s.new_recovery_codes(&me, here).await),
                    ]
                }
            };
            let all = [Some(Kind::Unproven); 9];
            // Signed in with the password a moment ago; since then there is an app.
            assert_eq!(unproven(me.clone()).await, all);

            let renew = async |code: &str, token: &str| {
                let (attempt, browser) = w.service.begin(t, None).await.unwrap();
                let who = (attempt.id, browser.as_deref().unwrap());
                w.service.try_code(t, who, code, Some(token), &here).await
            };
            let mut old = me.session.clone();
            old.token_hash = Fast.hash("mine");
            let mut tx = w.db.tenant(t).await.unwrap();
            let sql = "UPDATE sessions SET token = $1";
            let mine = sqlx::query(sql).bind(&old.token_hash).execute(tx.on());
            mine.await.unwrap();
            tx.commit().await.unwrap();
            let nobody = renew(&codes[0], "nobody's").await;
            assert_eq!(kind(nobody), Some(Kind::Precondition));
            let next = code(&secret, now() + Duration::seconds(30));
            let token = renew(&next, "mine").await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            assert_eq!(me.session.id, old.id, "the same session goes on");
            assert_eq!(me.session.methods, [Method::App]);
            w.service.new_app(&me, &site(t)).unwrap();

            let mut late = me.clone();
            late.session.signed_in_at -= PROOF_LENGTH + Duration::SECOND;
            assert_eq!(unproven(late).await, all);

            // A code for the drawer counts as a proof, or a lost phone could
            // not be replaced.
            let token = renew(&codes[0], &token).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            w.service.remove_app(&me, &here).await.unwrap();
            let me = w.service.authenticate(t, &token, &here).await.unwrap();
            assert!(!me.account.protected() && me.account.data().recovery.is_empty());
        })
        .await;
    }

    /// T29: neither the seed nor the hashes of the codes lie open.
    #[tokio::test]
    async fn no_seed_lies_open() {
        testdb::with(async |db| {
            let w = World::fast(db).await;
            let t = testdb::tenant(&w.db, "a").await;
            let (_, secret, codes) = w.with_app(t, &from("here")).await;
            let mut tx = w.db.tenant(t).await.unwrap();
            let sql = "SELECT app_seed, recovery FROM accounts";
            let (seed, recovery): (Vec<u8>, Vec<u8>) =
                sqlx::query_as(sql).fetch_one(tx.on()).await.unwrap();
            let holds = |text: &[u8], part: &[u8]| text.windows(part.len()).any(|w| w == part);
            assert!(!holds(&seed, &Apps.seed(&secret).unwrap()));
            assert!(!holds(&recovery, &Fast.hash(&codes[0])));
        })
        .await;
    }
}
