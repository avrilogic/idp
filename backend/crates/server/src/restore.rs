//! Brings a backup back into an empty database (docu/operations.md, "Backup and
//! restore"). It brings back what was gone already, too: a suspended account, a
//! removed passkey. So the journal ends again what was ended since, and sign-in
//! stays closed until somebody has read what is lost.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

use age::pq::Identity;
use idp_core::kernel::{Kind, Origin, Result, TenantId, Time, Uuid, refusal};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgConnection, Row};

use crate::backup::{END, FORMAT, KEPT, What, made_at};
use crate::db::Db;

/// What an entry of the journal means for data that is older than it.
struct Meaning {
    /// Ends it again. Reads the entry as `e`.
    ends: &'static [&'static str],
    /// What the backup does not have; somebody has to do it again.
    lost: Option<&'static str>,
    /// Finds what could not be ended, and what to say then.
    still: Option<(&'static str, &'static str)>,
}

const NOTHING: Meaning = Meaning {
    ends: &[],
    lost: None,
    still: None,
};

const fn ends(ends: &'static [&'static str]) -> Meaning {
    Meaning {
        ends,
        lost: None,
        still: None,
    }
}

const fn lost(what: &'static str) -> Meaning {
    let lost = Some(what);
    Meaning {
        ends: &[],
        lost,
        still: None,
    }
}

/// The entry, for the statements below. `id` is what it was done to.
const ENTRY: &str = "WITH e AS (SELECT $1::uuid AS tenant, $2::text AS id, $3::text AS before, \
     $4::text AS after, $5::timestamptz AS at, $6::uuid AS actor) ";

const NO_PASSWORD: &str = "UPDATE accounts a SET password = NULL, password_set_at = NULL FROM e \
     WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND password IS NOT NULL";
const NO_APP: &str = "UPDATE accounts a SET app_seed = NULL, app_added_at = NULL, app_step = NULL FROM e \
     WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND app_seed IS NOT NULL";
const NO_CODES: &str = "UPDATE accounts a SET recovery = NULL FROM e \
     WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND recovery IS NOT NULL";
const NO_CODES_OF_ACTOR: &str = "UPDATE accounts a SET recovery = NULL FROM e \
     WHERE a.tenant_id = e.tenant AND a.id = e.actor AND recovery IS NOT NULL \
           AND 'recovery' = ANY(string_to_array(e.after, ' '))";
const NO_PASSKEYS: &str =
    "DELETE FROM passkeys p USING e WHERE p.tenant_id = e.tenant AND p.account_id::text = e.id";
const NO_LINKS: &str = "DELETE FROM upstream_links l USING e WHERE l.tenant_id = e.tenant AND l.account_id::text = e.id";
/// Somebody else may have made them.
const NO_KEYS: &str =
    "DELETE FROM agents a USING e WHERE a.tenant_id = e.tenant AND a.account_id::text = e.id";
/// The one that the entry is about.
const NO_KEY: &str = "DELETE FROM agents a USING e WHERE a.tenant_id = e.tenant \
     AND 'agent:' || a.id IN (split_part(e.before, ' ', 1), split_part(e.after, ' ', 1))";
const NO_RIGHT: &str = "UPDATE accounts a SET is_admin = false FROM e \
     WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND is_admin";
const NO_RESET: &str = "UPDATE accounts a SET reset_at = NULL FROM e \
     WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND reset_at IS NOT NULL";

/// The address that a recovery or a reset left is in `after`. Those that came
/// after it go, or all others.
const NO_YOUNGER: &str = "DELETE FROM addresses a USING e, addresses o \
     WHERE o.tenant_id = e.tenant AND 'address:' || o.id = e.after \
           AND a.tenant_id = e.tenant AND a.account_id = o.account_id AND a.confirmed_at > o.confirmed_at";
const NO_OTHERS: &str = "DELETE FROM addresses a USING e, addresses o \
     WHERE o.tenant_id = e.tenant AND 'address:' || o.id = e.after \
           AND a.tenant_id = e.tenant AND a.account_id = o.account_id AND a.id <> o.id";
const NOT_PRIMARY: &str = "UPDATE addresses a SET is_primary = false FROM e \
     WHERE a.tenant_id = e.tenant AND a.account_id::text = e.id AND is_primary \
           AND EXISTS (SELECT FROM addresses n WHERE n.tenant_id = e.tenant AND 'address:' || n.id = e.after)";
const PRIMARY: &str = "UPDATE addresses a SET is_primary = true, mailed = false, recovery_until = NULL FROM e \
     WHERE a.tenant_id = e.tenant AND 'address:' || a.id = e.after AND NOT is_primary";
/// Mails follow the primary address again.
const NOT_MAILED: &str = "UPDATE addresses a SET mailed = false FROM e \
     WHERE a.tenant_id = e.tenant AND a.account_id::text = e.id AND mailed";
const MAILED: &str = "UPDATE addresses a SET mailed = true FROM e \
     WHERE a.tenant_id = e.tenant AND 'address:' || a.id = e.after AND NOT is_primary AND recovery_until IS NULL";
const NO_ROLE: &str = "UPDATE grants g SET taken_by = e.actor, taken_at = e.at FROM e \
     WHERE g.tenant_id = e.tenant AND 'grant:' || g.id = split_part(e.before, ' ', 1) AND taken_at IS NULL";
/// The same if a program had it.
const NO_ROLE_OF_A_PROGRAM: &str = "UPDATE program_grants g SET taken_by = e.actor, taken_at = e.at FROM e \
     WHERE g.tenant_id = e.tenant AND 'grant:' || g.id = split_part(e.before, ' ', 1) AND taken_at IS NULL";
/// An account whose right address came after the backup keeps the wrong ones:
/// without any there is no way back. Somebody has to look at it.
const STILL_OTHERS: (&str, &str) = (
    "SELECT FROM e JOIN addresses a ON a.tenant_id = e.tenant AND a.account_id::text = e.id \
     WHERE 'address:' || a.id <> coalesce(e.after, '')",
    "STILL THERE: addresses that were taken from this account. Suspend it, or start it over",
);

/// Every action the log knows; a test looks for new ones.
fn meaning(action: &str) -> Option<Meaning> {
    Some(match action {
        "account.suspend" => ends(&[
            "UPDATE accounts a SET state = 'suspended' FROM e \
             WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND state = 'active'",
            NO_RIGHT,
        ]),
        "account.resume" => ends(&["UPDATE accounts a SET state = 'active' FROM e \
             WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND state = 'suspended'"]),
        "account.leave" => ends(&[
            "UPDATE accounts a SET state = 'leaving', leaving_since = e.at, reset_at = NULL FROM e \
             WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND state <> 'leaving'",
            NO_RIGHT,
        ]),
        "account.bring_back" => ends(&[
            "UPDATE accounts a SET state = 'active', leaving_since = NULL FROM e \
             WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND state = 'leaving'",
        ]),
        "account.purge" => ends(&[
            // CASE, since the planner casts what a WHERE would leave out.
            "INSERT INTO gone_accounts (tenant_id, account_id, at) SELECT * FROM (SELECT tenant, \
                 CASE WHEN id ~ '^[0-9a-f-]{36}$' THEN id::uuid END AS id, at FROM e) p \
             WHERE id IS NOT NULL ON CONFLICT DO NOTHING",
            "DELETE FROM accounts a USING e WHERE a.tenant_id = e.tenant AND a.id::text = e.id",
        ]),
        "account.cleared" | "account.tick_off" => ends(&[
            "DELETE FROM client_accounts k USING e WHERE k.tenant_id = e.tenant \
             AND k.account_id::text = e.id AND 'client:' || k.client_id = e.after",
        ]),
        "account.take_admin" => ends(&[NO_RIGHT]),
        "account.stop_reset" => ends(&[NO_RESET]),
        // It may have taken a recovery code, and the log does not say which.
        "account.recover" => ends(&[
            NO_PASSWORD,
            NO_LINKS,
            NO_CODES,
            NO_YOUNGER,
            NOT_MAILED,
            NOT_PRIMARY,
            PRIMARY,
            NO_KEYS,
        ]),
        "account.start_over" => Meaning {
            ends: &[
                NO_PASSWORD,
                NO_APP,
                NO_CODES,
                NO_PASSKEYS,
                NO_LINKS,
                NO_KEYS,
                NO_RESET,
                NO_OTHERS,
                PRIMARY,
            ],
            lost: None,
            still: Some(STILL_OTHERS),
        },
        "account.reset" => Meaning {
            ends: &[
                NO_PASSWORD,
                NO_APP,
                NO_CODES,
                NO_PASSKEYS,
                NO_LINKS,
                NO_KEYS,
                NO_RESET,
                NO_RIGHT,
                NO_OTHERS,
                PRIMARY,
            ],
            lost: None,
            still: Some(STILL_OTHERS),
        },
        "account.set_groups" => Meaning {
            ends: &["DELETE FROM group_members m USING e \
                 WHERE m.tenant_id = e.tenant AND m.account_id::text = e.id \
                       AND NOT 'group:' || m.group_id = ANY(string_to_array(coalesce(e.after, ''), ' '))"],
            lost: Some("groups somebody was put into"),
            still: None,
        },
        "password.set" => ends(&[NO_PASSWORD]),
        "password.remove" => ends(&[NO_PASSWORD]),
        "app.add" => Meaning {
            ends: &[NO_APP],
            lost: Some("a new authenticator app"),
            still: None,
        },
        "app.remove" => ends(&[NO_APP]),
        "recovery.new" => Meaning {
            ends: &[NO_CODES],
            lost: Some("new recovery codes"),
            still: None,
        },
        // A recovery code is spent by using it, and the log does not say which.
        "session.start" | "session.renew" => ends(&[NO_CODES_OF_ACTOR]),
        "passkey.remove" => ends(&["DELETE FROM passkeys p USING e \
             WHERE p.tenant_id = e.tenant AND 'passkey:' || p.id = e.before"]),
        "address.set_primary" => ends(&[NOT_PRIMARY, PRIMARY]),
        "address.set_mail" => ends(&[NOT_MAILED, MAILED]),
        "address.use_everywhere" => Meaning {
            ends: &[NOT_MAILED, MAILED],
            lost: Some("by which address programs know somebody"),
            still: None,
        },
        "notifications.choose" => lost("which news somebody gets on which way"),
        "address.set_program" => lost("by which address a program knows somebody"),
        // The last one of an account stays: without it there is no way back.
        "address.remove" => Meaning {
            ends: &["DELETE FROM addresses a USING e \
                 WHERE a.tenant_id = e.tenant AND 'address:' || a.id = e.before AND NOT is_primary"],
            lost: None,
            still: Some((
                "SELECT FROM e JOIN addresses a ON a.tenant_id = e.tenant AND 'address:' || a.id = e.before",
                "STILL THERE: an address that was removed, since the one that took its place is lost. If \
                 somebody else reads it, suspend this account",
            )),
        },
        "upstream.unlink" => ends(&["DELETE FROM upstream_links l USING e \
             WHERE l.tenant_id = e.tenant AND 'link:' || l.id = e.before"]),
        "upstream.remove" => ends(&[
            "DELETE FROM upstreams u USING e WHERE u.tenant_id = e.tenant AND u.id::text = e.id",
        ]),
        "group.remove" => ends(&[
            "DELETE FROM groups g USING e WHERE g.tenant_id = e.tenant AND g.id::text = e.id",
        ]),
        "client.remove" => {
            ends(&["DELETE FROM clients c USING e WHERE c.tenant_id = e.tenant AND c.id = e.id"])
        }
        "client.forbid" => ends(&["DELETE FROM client_access a USING e \
             WHERE a.tenant_id = e.tenant AND a.client_id = e.id AND 'account:' || a.account_id = e.before"]),
        "client.set_access" => Meaning {
            ends: &[
                "UPDATE clients c SET everybody = false FROM e \
                 WHERE c.tenant_id = e.tenant AND c.id = e.id AND everybody AND e.after <> 'everybody'",
                "DELETE FROM client_access a USING e \
                 WHERE a.tenant_id = e.tenant AND a.client_id = e.id AND e.after <> 'everybody' \
                       AND NOT 'account:' || a.account_id = ANY(string_to_array(e.after, ' '))",
                "DELETE FROM client_groups g USING e \
                 WHERE g.tenant_id = e.tenant AND g.client_id = e.id AND e.after <> 'everybody' \
                       AND NOT 'group:' || g.group_id = ANY(string_to_array(e.after, ' '))",
            ],
            lost: Some("who may use a program"),
            still: None,
        },
        // An address that was taken out may be the reason for the change.
        "client.change" => Meaning {
            ends: &[
                "UPDATE clients c SET redirects = ARRAY(SELECT r FROM unnest(c.redirects) r \
                     WHERE r = ANY(string_to_array(split_part(substr(e.after, 11), '; after logout ', 1), ' '))) \
                 FROM e WHERE c.tenant_id = e.tenant AND c.id = e.id AND e.after LIKE 'redirects %'",
                "UPDATE clients c SET everybody = false FROM e \
                 WHERE c.tenant_id = e.tenant AND c.id = e.id AND everybody AND e.after LIKE '%; assigned; %'",
            ],
            lost: Some("settings of a program"),
            still: None,
        },
        "client.add_secret" => Meaning {
            ends: &[
                "DELETE FROM client_secrets s USING e WHERE s.tenant_id = e.tenant AND s.client_id = e.id",
            ],
            lost: Some("a new secret or key of a program; the older ones are gone, too"),
            still: None,
        },
        // Whoever had the key before must not come back with the backup.
        "client.renew" | "client.approve_anew" => Meaning {
            ends: &[
                "DELETE FROM client_secrets s USING e WHERE s.tenant_id = e.tenant AND s.client_id = e.id",
            ],
            lost: Some("the new key of a program; connect it anew once more"),
            still: None,
        },
        "role.take" => ends(&[NO_ROLE, NO_ROLE_OF_A_PROGRAM]),
        // The one before had another end.
        "role.give" => Meaning {
            ends: &[NO_ROLE, NO_ROLE_OF_A_PROGRAM],
            lost: Some("a role that was given"),
            still: None,
        },
        "own_role.remove" => ends(&[
            "UPDATE grants g SET taken_by = e.actor, taken_at = e.at FROM e WHERE g.tenant_id = e.tenant \
                 AND 'own_role:' || g.own_role = split_part(e.before, ' ', 1) AND taken_at IS NULL",
            "UPDATE program_grants g SET taken_by = e.actor, taken_at = e.at FROM e WHERE g.tenant_id = e.tenant \
                 AND 'own_role:' || g.own_role = split_part(e.before, ' ', 1) AND taken_at IS NULL",
            "UPDATE own_roles r SET gone_at = e.at FROM e WHERE r.tenant_id = e.tenant \
                 AND 'own_role:' || r.id = split_part(e.before, ' ', 1) AND gone_at IS NULL",
        ]),
        "own_role.set" => Meaning {
            ends: &[
                "UPDATE own_roles r SET actions = ARRAY(SELECT a FROM unnest(r.actions) a \
                     WHERE a = ANY(string_to_array(split_part(e.after, '; ', 1), ' '))) \
                 FROM e WHERE r.tenant_id = e.tenant AND 'own_role:' || r.id = split_part(e.after, ' ', 1)",
            ],
            lost: Some("a role of your own, or what it contains"),
            still: None,
        },
        "manifest.accept" | "manifest.allow" => {
            lost("what can be done in a program; it says so again when it starts anew")
        }
        // Its fence is gone, and nothing else shows it.
        "rule.set" => lost("a rule, or what it says; whatever it forbade is open"),
        "network.set" => lost("a network, or its addresses"),
        "client.knows_where" => Meaning {
            ends: &[
                "UPDATE catalogues c SET knows_where = false FROM e WHERE c.tenant_id = e.tenant \
                 AND c.client_id = e.id AND knows_where AND e.after LIKE 'no network counts%'",
            ],
            lost: Some("that a program knows where people are"),
            still: None,
        },
        "outpost.add" => lost("an outpost"),
        "outpost.new_line" => ends(&[
            "UPDATE outposts o SET line = NULL, line_ends_at = NULL FROM e \
             WHERE o.tenant_id = e.tenant AND o.id::text = e.id",
        ]),
        // Whoever had the key before must not come back with the backup.
        "outpost.join" => Meaning {
            ends: &[
                "DELETE FROM client_secrets s USING e, outpost_hosts h WHERE h.tenant_id = e.tenant \
                     AND h.outpost_id::text = e.id AND s.tenant_id = h.tenant_id AND s.client_id = h.client_id",
                "UPDATE outposts o SET line = NULL, line_ends_at = NULL, key = NULL, joined_at = NULL FROM e \
                     WHERE o.tenant_id = e.tenant AND o.id::text = e.id",
            ],
            lost: Some("that an outpost joined; give it a new line"),
            still: None,
        },
        "outpost.guard" => lost("a host that an outpost guards"),
        // A path that is not free any more may be the reason for the change.
        "outpost.change" => Meaning {
            ends: &[
                "UPDATE outpost_hosts h SET free = ARRAY(SELECT f FROM unnest(h.free) f \
                     WHERE f = ANY(string_to_array(split_part(substr(e.after, 6), ';', 1), ' '))) \
                 FROM e WHERE h.tenant_id = e.tenant AND h.client_id = e.id",
                "UPDATE outpost_hosts h SET sensitive = true FROM e WHERE h.tenant_id = e.tenant \
                     AND h.client_id = e.id AND e.after LIKE '%; sensitive'",
            ],
            lost: Some("how an outpost guards a host"),
            still: None,
        },
        "outpost.remove" => ends(&[
            "DELETE FROM clients c USING e, outpost_hosts h WHERE h.tenant_id = e.tenant \
                 AND h.outpost_id::text = e.id AND c.tenant_id = h.tenant_id AND c.id = h.client_id",
            "DELETE FROM outposts o USING e WHERE o.tenant_id = e.tenant AND o.id::text = e.id",
        ]),
        "agent.end" | "agent.reuse" => ends(&[NO_KEY]),
        // It may have been narrowed, or its secret was in the wrong hands.
        "agent.change" | "agent.new_secret" => Meaning {
            ends: &[NO_KEY],
            lost: Some("a key that was changed; its owner has to make it anew"),
            still: None,
        },
        "agent.make" => lost("a key; its owner has to make it anew"),
        "agent.connect" => lost("the connection of an app; its owner has to connect it anew"),
        "tenant.set_sign_up" => ends(&["UPDATE tenants t SET open_sign_up = false FROM e \
             WHERE t.id = e.tenant AND e.after = 'by invitation' AND open_sign_up"]),
        "tenant.set_asking" => ends(&["UPDATE tenants t SET programs_may_ask = false FROM e \
             WHERE t.id = e.tenant AND e.after = 'by a line' AND programs_may_ask"]),
        "account.set_only_here" => ends(&["UPDATE accounts a SET only_here = true FROM e \
             WHERE a.tenant_id = e.tenant AND a.id::text = e.id AND e.after = 'yes' AND NOT only_here"]),
        // The program has connected them; it says so when it compares.
        "account.move_in" => {
            lost("that somebody may use the program from which their account came")
        }
        "account.create" | "account.join" => lost("an account"),
        "account.give_admin" => lost("the right to administer"),
        "account.set_username" => lost("a username"),
        "account.plan_reset" => lost("a planned reset"),
        "address.add" => lost("an address"),
        "passkey.add" => lost("a passkey"),
        "upstream.link" => lost("a link to another service"),
        "upstream.set" => lost("the settings of another service"),
        "group.add" => lost("a group"),
        "client.create" | "client.connect" | "client.approve" => lost("a program"),
        "client.allow" => lost("somebody who may use a program"),
        "invitation.send" => lost("an invitation"),
        // A photo that somebody removed comes back; they see it and remove it.
        // So does a rule, and it only forbids.
        "account.rename"
        | "account.set_language"
        | "account.separate"
        | "account.told_duties"
        | "account.set_photo"
        | "account.remove_photo"
        | "act.confirm"
        | "agent.refuse_wish"
        | "agent.wish"
        | "asking.begin"
        | "asking.refuse"
        | "client.not_told"
        | "code.reuse"
        | "group.rename"
        | "invitation.withdraw"
        | "network.remove"
        // The program has it.
        | "notifications.choose_in_program"
        | "manifest.put_off"
        | "manifest.refuse"
        | "manifest.wait"
        | "pairing.make"
        | "pairing.refused"
        | "pairing.withdraw"
        | "passkey.rename"
        | "password.unlock"
        | "rule.remove"
        | "session.end"
        | "session.end_others"
        | "session.refuse"
        | "service_session.start"
        | "tenant.create"
        | "tenant.rename"
        | "tenant.set_gathering"
        | "visit.end" => NOTHING,
        _ if ["key.", "emergency.", "instance."]
            .iter()
            .any(|a| action.starts_with(a)) =>
        {
            NOTHING
        }
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Head {
    idp: String,
    format: u64,
    made_at: i64,
    schema: i64,
    epoch: i64,
}

#[derive(Deserialize)]
struct Table {
    table: String,
    columns: Vec<String>,
}

#[derive(Deserialize)]
struct Foot {
    rows: BTreeMap<String, u64>,
}

struct In {
    lines: Box<dyn BufRead + Send>,
    line: Vec<u8>,
}

impl In {
    fn open(path: &Path, what: What, key: &Identity) -> Result<(In, Head)> {
        let odd = |why: &str| refusal(Kind::Invalid, format!("{}: {why}", path.display()));
        let file = File::open(path).map_err(|e| odd(&e.to_string()))?;
        let age = age::Decryptor::new(BufReader::new(file)).map_err(|e| odd(&e.to_string()))?;
        let key = std::iter::once(key as &dyn age::Identity);
        let text = age.decrypt(key).map_err(|e| odd(&e.to_string()))?;
        let mut input = In {
            lines: Box::new(BufReader::new(text)),
            line: vec![],
        };
        input.read()?;
        let head: Head = serde_json::from_slice(&input.line)?;
        if head.idp != what.word() || head.format != FORMAT {
            return Err(odd(&format!("this is no {} of this version", what.word())));
        }
        Ok((input, head))
    }

    /// Reads the next line; without its end.
    fn read(&mut self) -> Result<()> {
        self.line.clear();
        self.lines.read_until(b'\n', &mut self.line)?;
        if self.line.pop() != Some(b'\n') {
            return Err(refusal(Kind::Invalid, "the file ends too early"));
        }
        Ok(())
    }

    /// Copies every table to the place that `place` names for it.
    async fn tables(
        &mut self,
        db: &mut PgConnection,
        place: impl Fn(&str) -> String,
    ) -> Result<()> {
        let mut rows = BTreeMap::new();
        loop {
            self.read()?;
            let Ok(t) = serde_json::from_slice::<Table>(&self.line) else {
                let foot: Foot = serde_json::from_slice(&self.line)?;
                if foot.rows != rows {
                    return Err(refusal(
                        Kind::Invalid,
                        "the file does not have all its rows",
                    ));
                }
                return Ok(());
            };
            // Both go into SQL. The file is authentic, but it costs nothing.
            let word = |s: &String| s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            if !KEPT.contains(&t.table.as_str()) || !t.columns.iter().all(word) {
                let odd = format!("an unknown table or column in the file: {}", t.table);
                return Err(refusal(Kind::Invalid, odd));
            }
            let (to, columns) = (place(&t.table), t.columns.join(", "));
            let mut copy = db
                .copy_in_raw(&format!("COPY {to} ({columns}) FROM STDIN"))
                .await?;
            let mut chunk = vec![];
            loop {
                self.read()?;
                if self.line == END.as_bytes() {
                    break;
                }
                chunk.extend_from_slice(&self.line);
                chunk.push(b'\n');
                if chunk.len() > 1 << 20 {
                    copy.send(std::mem::take(&mut chunk)).await?;
                }
            }
            copy.send(chunk).await?;
            rows.insert(t.table, copy.finish().await?);
        }
    }
}

/// Lets the owner of the tables see every tenant, or no longer.
async fn see_all(db: &mut PgConnection, all: bool) -> Result<()> {
    // A table does not change while a trigger waits for the end.
    let now = "SET CONSTRAINTS ALL IMMEDIATE";
    sqlx::query(now).execute(&mut *db).await?;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT relname::text FROM pg_class WHERE relkind = 'r' AND relrowsecurity \
         AND relnamespace = current_schema()::regnamespace",
    )
    .fetch_all(&mut *db)
    .await?;
    let force = if all { "NO FORCE" } else { "FORCE" };
    for table in tables {
        let sql = format!("ALTER TABLE {table} {force} ROW LEVEL SECURITY");
        sqlx::query(AssertSqlSafe(sql)).execute(&mut *db).await?;
    }
    Ok(())
}

/// One thing that happened after the backup.
#[derive(Debug, PartialEq)]
pub struct Since {
    pub at: Time,
    pub action: String,
    /// As in the log, e.g. `account:…`.
    pub object: String,
    /// The address of the account, if it is there.
    pub email: Option<String>,
    pub what: &'static str,
}

/// What the journal knew of the time after the backup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Journal {
    /// There was none, or it does not go with this backup.
    Missing,
    /// Nothing that the backup does not have. Its newest file is of this time.
    /// Perhaps nothing happened, perhaps newer files are missing.
    NothingNew(Time),
    /// Up to this seal.
    UpTo(Time),
}

/// What a restore did, for whoever opens sign-in again.
#[derive(Debug)]
pub struct Report {
    pub made_at: Time,
    pub journal: Journal,
    pub ended: Vec<Since>,
    pub lost: Vec<Since>,
    /// The hosts of tenants that came after the backup.
    pub tenants: Vec<String>,
}

/// Restores the backup `from` into the empty database, and what the journal in
/// `journal` knows since.
pub async fn restore(
    db: &Db,
    from: &Path,
    journal: Option<&Path>,
    key: &str,
    now: Time,
) -> Result<Report> {
    let key: Identity = key.trim().parse().map_err(|e| {
        refusal(
            Kind::Invalid,
            format!("this is not the private key of the backups: {e}"),
        )
    })?;
    if db.version().await?.is_some() {
        return Err(refusal(
            Kind::Precondition,
            "the database is not empty; a backup goes into a new one only",
        ));
    }
    let (mut backup, head) = In::open(from, What::Backup, &key)?;
    let made_at = Time::from_unix_timestamp(head.made_at)?;
    db.migrate_to(head.schema).await?;

    let mut tx = db.no_tenant().begin().await?;
    see_all(&mut tx, true).await?;
    backup.tables(&mut tx, str::to_owned).await?;
    // From here on nobody signs in, whatever happens next.
    // The epoch is higher than any that went before, also if the same backup is
    // restored twice: programs refuse rights that are older than theirs (T23).
    let begin = "UPDATE installation SET epoch = greatest(epoch + 1, extract(epoch FROM now())::bigint), \
                 sign_in_open = false";
    // There is one instance again, whatever there was.
    let one = "UPDATE installation SET term = 0, writer = 1, alone_since = NULL, alone_by_person = false, \
               term_by = '', term_told = '0'";
    sqlx::query(begin).execute(&mut *tx).await?;
    see_all(&mut tx, false).await?;
    tx.commit().await?;
    db.migrate().await?;
    sqlx::query(one).execute(db.no_tenant()).await?;

    let mut report = Report {
        made_at,
        journal: Journal::Missing,
        ended: vec![],
        lost: vec![],
        tenants: vec![],
    };
    let mut tx = db.no_tenant().begin().await?;
    see_all(&mut tx, true).await?;
    // Their tokens change by the hour and are in no backup.
    sqlx::query("DELETE FROM agents WHERE client IS NOT NULL")
        .execute(&mut *tx)
        .await?;
    // Whoever used one since then must not be able to use it again.
    let lines = "UPDATE outposts SET line = NULL, line_ends_at = NULL WHERE line IS NOT NULL";
    sqlx::query(lines).execute(&mut *tx).await?;
    if let Some(dir) = journal {
        read_journal(&mut tx, dir, &key, head.epoch, &mut report).await?;
    }
    let next = "SELECT setval(pg_get_serial_sequence('audit', 'number'), \
                (SELECT coalesce(max(number), 0) + 1 FROM audit), false)";
    sqlx::query(next).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE tenants t SET journaled = \
         (SELECT coalesce(max(up_to), 0) FROM audit_seals s WHERE s.tenant_id = t.id)",
    )
    .execute(&mut *tx)
    .await?;
    see_all(&mut tx, false).await?;
    tx.commit().await?;

    note(db, now, "emergency.restore", Some(made_at)).await?;
    Ok(report)
}

/// Writes into the log of every tenant what was done.
async fn note(db: &Db, now: Time, action: &'static str, after: Option<Time>) -> Result<()> {
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants")
        .fetch_all(db.no_tenant())
        .await?;
    for t in tenants {
        let mut note = Origin::command().note(now, action, "tenant", t);
        note.after = after.map(|at| at.to_string());
        let mut tx = db.tenant(TenantId(t)).await?;
        tx.note(&note).await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Adds the entries of the journal to the log, and ends again what they ended.
async fn read_journal(
    tx: &mut PgConnection,
    dir: &Path,
    key: &Identity,
    epoch: i64,
    report: &mut Report,
) -> Result<()> {
    let mut files = vec![];
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        files.extend(made_at(What::Journal, &name).map(|at| (at, path)));
    }
    files.sort();
    // An entry that was not in the backup yet is in a later file: the
    // journal writes only what is sealed, and the seal waits for all.
    let later = files.split_off(files.partition_point(|(at, _)| *at < report.made_at));
    for table in ["audit", "audit_seals"] {
        let sql = format!("CREATE TEMP TABLE new_{table} (LIKE {table}) ON COMMIT DROP");
        sqlx::query(AssertSqlSafe(sql)).execute(&mut *tx).await?;
    }
    let (mut newest, mut other_epoch) = (None, false);
    for (at, path) in later {
        let (mut file, head) = In::open(&path, What::Journal, key)?;
        // Another epoch counted the entries anew.
        if head.epoch == epoch {
            file.tables(tx, |table| format!("new_{table}")).await?;
            newest = Some(at);
        } else {
            other_epoch = true;
        }
    }
    // A file of the same second may hold only what the backup has, too.
    let up_to = sqlx::query_scalar(
        "SELECT max(at) FROM new_audit_seals n WHERE NOT EXISTS \
         (SELECT FROM audit_seals s WHERE s.tenant_id = n.tenant_id AND s.up_to = n.up_to)",
    )
    .fetch_one(&mut *tx)
    .await?;
    report.journal = match (up_to, newest) {
        (Some(at), _) => Journal::UpTo(at),
        // Things did happen since, and none of them is ended here.
        (None, _) if other_epoch => Journal::Missing,
        (None, Some(at)) => Journal::NothingNew(at),
        // The older files only say that there is a journal. One that cannot be
        // read, perhaps since it has another key, does not stop the restore.
        (None, None) => files
            .iter()
            .rev()
            .find(|(_, path)| {
                In::open(path, What::Journal, key).is_ok_and(|(_, head)| head.epoch == epoch)
            })
            .map_or(Journal::Missing, |(at, _)| Journal::NothingNew(*at)),
    };
    report.tenants = sqlx::query_scalar(
        "SELECT DISTINCT after FROM new_audit WHERE action = 'tenant.create' AND after IS NOT NULL \
         AND tenant_id NOT IN (SELECT id FROM tenants) ORDER BY 1",
    )
    .fetch_all(&mut *tx)
    .await?;
    let entries = sqlx::query(
        "WITH added AS (INSERT INTO audit OVERRIDING SYSTEM VALUE \
             SELECT DISTINCT * FROM new_audit WHERE tenant_id IN (SELECT id FROM tenants) \
             ON CONFLICT DO NOTHING RETURNING *) \
         SELECT * FROM added ORDER BY number",
    )
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO audit_seals SELECT DISTINCT * FROM new_audit_seals \
         WHERE tenant_id IN (SELECT id FROM tenants) ON CONFLICT DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;

    for row in entries {
        let (action, object): (String, String) = (row.try_get("action")?, row.try_get("object")?);
        let since = |what| -> Result<Since> {
            Ok(Since {
                at: row.try_get("at")?,
                action: action.clone(),
                object: object.clone(),
                email: None,
                what,
            })
        };
        let Some(meaning) = meaning(&action) else {
            report
                .lost
                .push(since("something this version does not know")?);
            continue;
        };
        let id = object.split_once(':').map_or("", |(_, id)| id);
        let (before, after): (Option<String>, Option<String>) =
            (row.try_get("before")?, row.try_get("after")?);
        let run = |sql: &str| -> Result<_> {
            Ok(sqlx::query(AssertSqlSafe(format!("{ENTRY}{sql}")))
                .bind(row.try_get::<Uuid, _>("tenant_id")?)
                .bind(id.to_owned())
                .bind(before.clone())
                .bind(after.clone())
                .bind(row.try_get::<Time, _>("at")?)
                .bind(row.try_get::<Option<Uuid>, _>("actor")?))
        };
        // The triggers want to know whose rows these are.
        sqlx::query("SELECT set_config('idp.tenant', $1, true)")
            .bind(row.try_get::<Uuid, _>("tenant_id")?.to_string())
            .execute(&mut *tx)
            .await?;
        let mut changed = 0;
        for sql in meaning.ends {
            changed += run(sql)?.execute(&mut *tx).await?.rows_affected();
        }
        if changed > 0 {
            report.ended.push(since("")?);
        }
        if let Some(what) = meaning.lost {
            report.lost.push(since(what)?);
        }
        if let Some((sql, what)) = meaning.still
            && run(sql)?.fetch_optional(&mut *tx).await?.is_some()
        {
            report.lost.push(since(what)?);
        }
    }
    for s in report.ended.iter_mut().chain(&mut report.lost) {
        s.email = sqlx::query_scalar(
            "SELECT email FROM addresses WHERE 'account:' || account_id = $1 AND is_primary",
        )
        .bind(&s.object)
        .fetch_optional(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Lets people sign in again.
pub async fn open(db: &Db, now: Time) -> Result<()> {
    let done = sqlx::query("UPDATE installation SET sign_in_open = true WHERE NOT sign_in_open")
        .execute(db.no_tenant())
        .await?;
    if done.rows_affected() == 0 {
        return Err(refusal(Kind::Precondition, "sign-in is open already"));
    }
    note(db, now, "emergency.open", None).await
}

pub async fn is_open(db: &Db) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT sign_in_open FROM installation")
        .fetch_optional(db.no_tenant())
        .await?
        .unwrap_or(true))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use super::*;
    use crate::backup::{Backups, new_key};
    use crate::config::Config;
    use crate::db::testdb;
    use crate::seal::Keys;
    use crate::{Parts, audit, now};

    /// Every action that the core writes, by its form in the code.
    fn actions() -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut open = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../core/src")];
        while let Some(dir) = open.pop() {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.ends_with("tests") || path.ends_with("tests.rs") {
                    continue;
                } else if path.is_dir() {
                    open.push(path);
                    continue;
                }
                let text = fs::read_to_string(path).unwrap();
                let code = text.split("#[cfg(test)]").next().unwrap();
                found.extend(code.split('"').skip(1).step_by(2).map(str::to_owned));
            }
        }
        let small =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        found.retain(|s| {
            let parts = s.split_once('.');
            // The core also names two hosts of Google, and what a program may ask for.
            parts.is_some_and(|(kind, what)| {
                let asked = ["ssf", "access"].contains(&kind);
                small(kind) && small(what) && what != "com" && !asked
            })
        });
        found
    }

    #[tokio::test]
    async fn every_action_has_a_meaning() {
        let all = actions();
        assert!(all.len() > 40, "the test looks in the wrong place");
        testdb::with(async |db| {
            for action in all {
                let meaning = meaning(&action);
                let meaning = meaning.unwrap_or_else(|| panic!("what does {action} mean?"));
                let still = meaning.still.map(|(sql, _)| sql);
                for sql in meaning.ends.iter().copied().chain(still) {
                    let mut tx = db.tenant(TenantId(Uuid::nil())).await.unwrap();
                    let done = sqlx::query(AssertSqlSafe(format!("{ENTRY}{sql}")))
                        .bind(Uuid::nil())
                        .bind("x")
                        .bind(None::<String>)
                        .bind("x")
                        .bind(now())
                        .bind(None::<Uuid>);
                    let done = done.execute(tx.on()).await;
                    done.unwrap_or_else(|e| panic!("{action}: {e}\n{sql}"));
                }
            }
        })
        .await;
    }

    struct World {
        parts: Parts,
        backups: Backups,
        dir: PathBuf,
    }

    impl World {
        async fn new(db: &Db, keys: &str, key: &str) -> World {
            let cfg = Config::load(|name| (name == "IDP_DATABASE_URL").then(|| "x".into()));
            let keys = Keys::parse(keys).unwrap();
            db.check_key(&keys).await.unwrap();
            let dir = std::env::temp_dir().join(format!("idp-{}", Uuid::now_v7()));
            World {
                parts: Parts::new(&cfg.unwrap(), db.clone(), keys).await.unwrap(),
                backups: Backups::new(db.clone(), dir.to_str().unwrap(), key).unwrap(),
                dir,
            }
        }

        async fn person(&self, t: TenantId, email: &str) -> Uuid {
            let me = Origin::command();
            // What COPY has to write in another way.
            let name = "Ada \\. \"B\"\u{e9}";
            let made = self.parts.accounts.create(t, &me, email, name, false);
            made.await.unwrap().0.data().id
        }

        async fn seal(&self, t: TenantId) {
            audit::pg::seal(&self.parts.db, t, now()).await.unwrap();
        }
    }

    async fn one<T>(db: &Db, t: TenantId, sql: &'static str) -> T
    where
        T: Send + Unpin + sqlx::Type<sqlx::Postgres> + for<'a> sqlx::Decode<'a, sqlx::Postgres>,
    {
        let mut tx = db.tenant(t).await.unwrap();
        sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
    }

    /// US4.2: what was ended after the backup is not back.
    #[tokio::test]
    async fn a_restore_ends_again_what_was_ended() {
        let ((private, public), line) = (new_key(), Keys::new_line());
        testdb::with(async |db| {
            let w = World::new(&db, &line, &public).await;
            let me = Origin::command();
            let t = w.parts.sites.tenants.create(&me, "id.test", None, "T");
            let t = t.await.unwrap().id;
            let bob = w.person(t, "bob@example.test").await;
            let carl = w.person(t, "carl@example.test").await;
            let eve = w.person(t, "eve@example.test").await;
            let key = Uuid::now_v7();
            let mut tx = db.tenant(t).await.unwrap();
            for id in [key, Uuid::now_v7()] {
                sqlx::query(
                    "INSERT INTO passkeys (tenant_id, id, account_id, credential_id, credential, name, created_at) \
                     VALUES ($1, $2, $3, $4, '{}', E'a\\tb\\nc', now())",
                )
                .bind(t.0)
                .bind(id)
                .bind(carl)
                .bind(id.as_bytes().as_slice())
                .execute(tx.on())
                .await
                .unwrap();
            }
            // Both are family, which has a role at the wiki; Bob has one more.
            let [family, theirs, his, night] = [(); 4].map(|()| Uuid::now_v7());
            for sql in [
                "INSERT INTO groups (tenant_id, id, name) VALUES ($1, $2, 'family')",
                "INSERT INTO group_members (tenant_id, group_id, account_id) SELECT $1, $2, unnest(ARRAY[$3, $4])",
                "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                      algorithm, proof, pkce_optional, created_at, icon) \
                 VALUES ($1, 'wiki', 1, 'Wiki', '{}', '{}', true, 'ES256', 'secret', false, now(), '')",
                "INSERT INTO own_roles (tenant_id, id, client_id, name, actions, made_with) \
                 VALUES ($1, $7, 'wiki', 'Night', '{page.edit,page.read}', 1)",
                "INSERT INTO grants (tenant_id, id, client_id, own_role, group_id, account_id, why, given_at) \
                 VALUES ($1, $5, 'wiki', $7, $2, NULL, '', now()), ($1, $6, 'wiki', $7, NULL, $3, '', now())",
            ] {
                // Every statement gets all of them.
                let sql = format!("WITH x AS (SELECT $1::uuid, $2::uuid, $3::uuid, $4::uuid, $5::uuid, \
                                   $6::uuid, $7::uuid) {sql}");
                let ids = [t.0, family, bob, carl, theirs, his, night];
                let query = sqlx::query(AssertSqlSafe(sql));
                let query = ids.into_iter().fold(query, |query, id| query.bind(id));
                query.execute(tx.on()).await.unwrap();
            }
            // A program has two roles there as well.
            let taken = Uuid::now_v7();
            for sql in [
                "INSERT INTO clients (tenant_id, id, version, name, redirects, after_logout, everybody, \
                                      algorithm, proof, pkce_optional, created_at, icon) \
                 SELECT $1, 'digest', 1, 'Digest', '{}', '{}', false, 'ES256', 'key', false, now(), '' \
                 WHERE $2 IS NOT NULL",
                "INSERT INTO program_grants (tenant_id, id, client_id, role, program_id, why, given_at) \
                 VALUES ($1, gen_random_uuid(), 'wiki', 'reader', 'digest', '', now()), \
                        ($1, $2, 'wiki', 'editor', 'digest', '', now())",
            ] {
                let query = sqlx::query(sql).bind(t.0).bind(taken);
                query.execute(tx.on()).await.unwrap();
            }
            // Two keys of Carl, and an app that he connected.
            let ended = Uuid::now_v7();
            for (id, name, client) in [
                (Uuid::now_v7(), "kept", None),
                (ended, "ended", None),
                (Uuid::now_v7(), "app", Some("https://app.example/x")),
            ] {
                sqlx::query(
                    "INSERT INTO agents (tenant_id, id, version, account_id, name, is_agent, client, created_at, \
                                         until, secret) \
                     VALUES ($1, $2, 1, $3, $4, true, $5, now(), now() + interval '1 day', \
                             CASE WHEN $5 IS NULL THEN '\\x01'::bytea END)",
                )
                .bind(t.0)
                .bind(id)
                .bind(carl)
                .bind(name)
                .bind(client)
                .execute(tx.on())
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
            // Its line is open; whoever uses it later is not in the backup.
            w.parts.outposts.add(t, &me, "home").await.unwrap();
            w.seal(t).await;
            let (backup, rows) = w.backups.dump(now()).await.unwrap();
            assert!(rows > 10, "{rows}");

            // One second later: the names of the files say no more.
            let later = now() + idp_core::kernel::Duration::seconds(1);
            w.parts.accounts.suspend(t, &me, bob).await.unwrap();
            let dora = w.person(t, "dora@example.test").await;
            let mut tx = db.tenant(t).await.unwrap();
            let mut note = me.note(later, "passkey.remove", "account", carl);
            note.before = Some(format!("passkey:{key}"));
            tx.note(&note).await.unwrap();
            // Carl has another address since, which the backup does not know.
            let its = "SELECT 'address:' || id FROM addresses WHERE account_id = $1";
            let its = sqlx::query_scalar(its).bind(carl).fetch_one(tx.on());
            let mut note = me.note(later, "address.remove", "account", carl);
            note.before = Some(its.await.unwrap());
            tx.note(&note).await.unwrap();
            let purge = me.note(later, "account.purge", "account", eve);
            tx.note(&purge).await.unwrap();
            for (action, kind, id, before, after) in [
                ("agent.end", "account", carl.to_string(), format!("agent:{ended} \"ended\"; wiki: read"), ""),
                ("role.take", "client", "wiki".to_owned(), format!("grant:{his} Night for account:{bob}"), ""),
                ("role.take", "client", "wiki".to_owned(), format!("grant:{taken} Editor for client:digest"), ""),
                ("account.set_groups", "account", carl.to_string(), format!("group:{family}"), ""),
                ("client.set_access", "client", "wiki".to_owned(), "everybody".to_owned(), "nobody"),
            ] {
                let mut note = me.note(later, action, kind, id);
                (note.before, note.after) = (Some(before), Some(after.to_owned()));
                tx.note(&note).await.unwrap();
            }
            let mut note = me.note(later, "own_role.set", "client", "wiki");
            note.after = Some(format!("own_role:{night} page.read page.new; Night"));
            tx.note(&note).await.unwrap();
            tx.commit().await.unwrap();
            w.seal(t).await;
            w.backups.journal(later).await.unwrap();
            w.backups.journal(later).await.unwrap(); // Nothing new, no file.
            let entries: i64 = one(&db, t, "SELECT count(*) FROM audit").await;

            let from = w.dir.join(&backup);
            let wrong = restore(&db, &from, None, &new_key().0, now()).await;
            assert_eq!(wrong.unwrap_err().kind(), Some(Kind::Precondition), "not empty");

            testdb::empty(async |new| {
                let wrong = restore(&new, &from, None, &new_key().0, now()).await;
                assert_eq!(wrong.unwrap_err().kind(), Some(Kind::Invalid), "another key");
                assert_eq!(new.version().await.unwrap(), None, "still empty");

                let done = restore(&new, &from, Some(&w.dir), &private, now()).await.unwrap();
                let said = |all: &[Since]| -> Vec<String> {
                    all.iter().map(|s| format!("{} {}", s.action, s.object)).collect()
                };
                assert_eq!(
                    said(&done.ended),
                    [
                        format!("account.suspend account:{bob}"),
                        format!("passkey.remove account:{carl}"),
                        format!("account.purge account:{eve}"),
                        format!("agent.end account:{carl}"),
                        "role.take client:wiki".to_owned(),
                        "role.take client:wiki".to_owned(),
                        format!("account.set_groups account:{carl}"),
                        "client.set_access client:wiki".to_owned(),
                        "own_role.set client:wiki".to_owned(),
                    ]
                );
                assert_eq!(done.ended[0].email.as_deref(), Some("bob@example.test"));
                assert_eq!(
                    said(&done.lost),
                    [
                        format!("account.create account:{dora}"),
                        format!("address.remove account:{carl}"),
                        format!("account.set_groups account:{carl}"),
                        "client.set_access client:wiki".to_owned(),
                        "own_role.set client:wiki".to_owned(),
                    ]
                );
                assert!(done.lost[1].what.starts_with("STILL THERE"));
                assert!(matches!(done.journal, Journal::UpTo(at) if at > done.made_at));

                let state = "SELECT string_agg(state, ' ' ORDER BY id) FROM accounts";
                assert_eq!(one::<String>(&new, t, state).await, "suspended active");
                // Programs that still have her hear it once more (FR-1809).
                let gone = "SELECT account_id FROM gone_accounts";
                assert_eq!(one::<Uuid>(&new, t, gone).await, eve);
                let name = "SELECT max(name) FROM passkeys HAVING count(*) = 1";
                assert_eq!(one::<String>(&new, t, name).await, "a\tb\nc");
                let keys = "SELECT string_agg(name, ' ') FROM agents";
                assert_eq!(one::<String>(&new, t, keys).await, "kept");
                let roles = "SELECT (SELECT string_agg(id::text, ' ') FROM grants WHERE taken_at IS NULL) \
                             || (SELECT array_to_string(actions, ' ', '?') FROM own_roles) \
                             || (SELECT count(*) FROM group_members)";
                assert_eq!(one::<String>(&new, t, roles).await, format!("{theirs}page.read1"));
                let programs = "SELECT string_agg(role, ' ') FROM program_grants WHERE taken_at IS NULL";
                assert_eq!(one::<String>(&new, t, programs).await, "reader");
                let open_lines = "SELECT count(line) + count(line_ends_at) FROM outposts";
                assert_eq!(one::<i64>(&db, t, open_lines).await, 2);
                assert_eq!(one::<i64>(&new, t, open_lines).await, 0);
                let epoch = "SELECT epoch FROM installation";
                let closed = "SELECT count(*) FROM installation WHERE NOT sign_in_open";
                assert_eq!(one::<i64>(&new, t, closed).await, 1);
                let before: i64 = one(&db, t, epoch).await;
                assert!(one::<i64>(&new, t, epoch).await > before);

                // The log is whole, and goes on after it.
                assert_eq!(one::<i64>(&new, t, "SELECT count(*) FROM audit").await, entries + 1);
                audit::pg::seal(&new, t, now()).await.unwrap();
                let sealed = audit::pg::check(&new, t).await.unwrap().unwrap();
                assert_eq!(i64::try_from(sealed).unwrap(), entries + 1);

                // The same secrets open, and nobody gets in before somebody says so.
                let again = World::new(&new, &line, &public).await;
                assert!(!is_open(&new).await.unwrap());
                let found = again.parts.accounts.find(t, "bob@example.test").await;
                assert_eq!(found.unwrap().data().id, bob);
                open(&new, now()).await.unwrap();
                assert!(is_open(&new).await.unwrap());
                fs::remove_dir_all(again.dir).unwrap();
            })
            .await;
            fs::remove_dir_all(w.dir).unwrap();
        })
        .await;
    }

    /// A journal without anything new is not a missing one, and does not say
    /// either that nothing happened.
    #[tokio::test]
    async fn a_journal_with_nothing_new_is_not_a_missing_one() {
        let ((private, public), line) = (new_key(), Keys::new_line());
        testdb::with(async |db| {
            let w = World::new(&db, &line, &public).await;
            let me = Origin::command();
            let t = w.parts.sites.tenants.create(&me, "id.test", None, "T");
            let t = t.await.unwrap().id;
            w.seal(t).await;
            let read = async |backup: &str, journal: &Path| {
                let from = w.dir.join(backup);
                let mut read = None;
                testdb::empty(async |new| {
                    let done = restore(&new, &from, Some(journal), &private, now()).await;
                    read = Some(done.unwrap().journal);
                })
                .await;
                read.unwrap()
            };
            // As every night: the journal and then the backup, at one time.
            let night = now().replace_nanosecond(0).unwrap();
            let minute = idp_core::kernel::Duration::MINUTE;
            w.backups.journal(night).await.unwrap();
            let (same, _) = w.backups.dump(night).await.unwrap();
            assert_eq!(read(&same, &w.dir).await, Journal::NothingNew(night));
            let (later, _) = w.backups.dump(night + minute).await.unwrap();
            assert_eq!(read(&later, &w.dir).await, Journal::NothingNew(night));

            let none = w.dir.join("none");
            fs::create_dir(&none).unwrap();
            assert_eq!(read(&later, &none).await, Journal::Missing);

            // After a restore, the files from before do not count.
            let next = "UPDATE installation SET epoch = epoch + 1";
            sqlx::query(next).execute(db.no_tenant()).await.unwrap();
            let (restored, _) = w.backups.dump(night + minute * 2).await.unwrap();
            assert_eq!(read(&restored, &w.dir).await, Journal::Missing);
            // Nor do the files after it for a backup from before.
            w.person(t, "ada@example.test").await;
            w.seal(t).await;
            w.backups.journal(night + minute * 3).await.unwrap();
            assert_eq!(read(&later, &w.dir).await, Journal::Missing);
            fs::remove_dir_all(&w.dir).unwrap();
        })
        .await;
    }
}
