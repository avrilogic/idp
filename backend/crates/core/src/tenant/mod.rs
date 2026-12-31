//! Tenants: closed worlds beside each other, chosen by the host name alone
//! (docu/accounts.md, "Tenants"). A tenant has no states yet, so there is no
//! aggregate here.

use std::sync::Arc;

use crate::kernel::{Clock, Ids, Kind, Note, Origin, Result, TenantId, Time, async_trait, refusal};

const MAX_HOST: usize = 253;
const MAX_NAME: usize = 80;
/// Longer than this nobody shall wait to hear what has changed (T15).
const MOST_MINUTES: i32 = 10;
const USUAL_MINUTES: i32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Tenant {
    pub id: TenantId,
    pub name: String,
    /// Where people and programs find it; also in every token.
    pub host: String,
    /// Where its own services ask, past the reverse proxy.
    pub internal_host: Option<String>,
    /// Whether anybody may open an account, or only who was invited.
    pub open_sign_up: bool,
    /// Whether programs may ask to be connected without a pairing key.
    pub programs_may_ask: bool,
    /// What people change in their account goes out in one mail, once so many
    /// minutes have passed without another change; 0: each at once.
    pub gather_minutes: i32,
    pub created_at: Time,
}

/// By which of its two names a tenant was called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Public,
    Internal,
}

/// Keeps the tenants. Every method is one transaction.
#[async_trait]
pub trait Store: Send + Sync {
    /// Adds a tenant; `Kind::Exists` if somebody has one of its hosts.
    async fn insert(&self, t: &Tenant, note: &Note) -> Result<()>;
    async fn by_host(&self, host: &str) -> Result<Option<(Tenant, Side)>>;
    async fn all(&self) -> Result<Vec<TenantId>>;
    async fn by_id(&self, id: TenantId) -> Result<Option<Tenant>>;
    /// Saves name and settings.
    async fn save(&self, t: &Tenant, notes: &[Note]) -> Result<()>;
}

pub struct Service {
    pub store: Arc<dyn Store>,
    pub now: Clock,
    pub new_id: Ids,
}

impl Service {
    pub async fn create(
        &self,
        origin: &Origin,
        host: &str,
        internal_host: Option<&str>,
        name: &str,
    ) -> Result<Tenant> {
        let t = Tenant {
            id: TenantId((self.new_id)()),
            name: clean_name(name)?,
            host: clean_host(host)?,
            internal_host: internal_host.map(clean_host).transpose()?,
            open_sign_up: false,
            programs_may_ask: true,
            gather_minutes: USUAL_MINUTES,
            created_at: (self.now)(),
        };
        if t.internal_host.as_ref() == Some(&t.host) {
            return Err(refusal(
                Kind::Invalid,
                "the internal host must differ from the public one",
            ));
        }
        let mut note = origin.note(t.created_at, "tenant.create", "tenant", t.id.0);
        note.after = Some(t.host.clone());
        self.store.insert(&t, &note).await?;
        Ok(t)
    }

    /// The tenant a request is for. There is no default: an unknown host has
    /// none.
    pub async fn find(&self, host: &str) -> Result<Option<(Tenant, Side)>> {
        match clean_host(host) {
            Ok(host) => self.store.by_host(&host).await,
            Err(_) => Ok(None),
        }
    }

    /// The tenant with this public host, for the command line.
    pub async fn named(&self, host: &str) -> Result<Tenant> {
        match self.find(host).await? {
            Some((t, Side::Public)) => Ok(t),
            _ => Err(refusal(
                Kind::NotFound,
                format!("there is no tenant with the host {host:?}"),
            )),
        }
    }

    pub async fn all(&self) -> Result<Vec<TenantId>> {
        self.store.all().await
    }

    pub async fn by_id(&self, id: TenantId) -> Result<Tenant> {
        let found = self.store.by_id(id).await?;
        found.ok_or_else(|| refusal(Kind::NotFound, "there is no such tenant"))
    }

    /// Changes what administrators may set. Each setting that changes has an
    /// entry of its own in the log.
    pub async fn change(
        &self,
        id: TenantId,
        by: &Origin,
        name: &str,
        open_sign_up: bool,
        programs_may_ask: bool,
        gather_minutes: i32,
    ) -> Result<()> {
        if !(0..=MOST_MINUTES).contains(&gather_minutes) {
            let text = format!("mails about changes wait 0 to {MOST_MINUTES} minutes");
            return Err(refusal(Kind::Invalid, text));
        }
        let before = self.by_id(id).await?;
        let after = Tenant {
            name: clean_name(name)?,
            open_sign_up,
            programs_may_ask,
            gather_minutes,
            ..before.clone()
        };
        let mut notes = vec![];
        let mut changed = |action, before: String, after: String| {
            if before != after {
                let mut note = by.note((self.now)(), action, "tenant", id.0);
                (note.before, note.after) = (Some(before), Some(after));
                notes.push(note);
            }
        };
        changed("tenant.rename", before.name, after.name.clone());
        let words = [before.open_sign_up, open_sign_up].map(|open| match open {
            true => "open".to_owned(),
            false => "by invitation".to_owned(),
        });
        let [was, is] = words;
        changed("tenant.set_sign_up", was, is);
        let words = [before.programs_may_ask, programs_may_ask].map(|ask| match ask {
            true => "programs ask".to_owned(),
            false => "by a line".to_owned(),
        });
        let [was, is] = words;
        changed("tenant.set_asking", was, is);
        let words = [before.gather_minutes, gather_minutes].map(|m| format!("{m} min"));
        let [was, is] = words;
        changed("tenant.set_gathering", was, is);
        self.store.save(&after, &notes).await
    }
}

fn clean_name(s: &str) -> Result<String> {
    let s = s.trim();
    if !(1..=MAX_NAME).contains(&s.chars().count()) {
        return Err(refusal(
            Kind::Invalid,
            format!("the name must have 1 to {MAX_NAME} characters"),
        ));
    }
    Ok(s.to_owned())
}

/// A host as browsers send it: lower case, with a port only if it is not the
/// usual one.
fn clean_host(s: &str) -> Result<String> {
    let s = s.trim().to_lowercase();
    let (name, port) = s.split_once(':').unwrap_or((&s, "1"));
    let label = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let ok = s.len() <= MAX_HOST
        && name.split('.').all(label)
        && port.bytes().all(|b| b.is_ascii_digit())
        && port
            .parse::<u16>()
            .is_ok_and(|p| ![0, 80, 443].contains(&p));
    if !ok {
        return Err(refusal(
            Kind::Invalid,
            format!(
                "{s:?} is no host name; write it like id.example.org, without https:// and without port 443"
            ),
        ));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        for (given, kept) in [
            (" ID.Example.org ", "id.example.org"),
            ("localhost:5173", "localhost:5173"),
            ("127.0.0.1:8860", "127.0.0.1:8860"),
        ] {
            assert_eq!(clean_host(given).unwrap(), kept);
        }
        for bad in [
            "",
            "https://id.example.org",
            "id.example.org/",
            "id.example.org:443",
            "id.example.org:",
            "id..org",
            "-id.org",
            "id example.org",
            "a@b.org",
            "id.example.org:99999",
            "a:1:2",
        ] {
            assert!(clean_host(bad).is_err(), "{bad:?}");
        }
    }
}
