//! Reading the audit log. Its entries are written by the stores, in the
//! transaction of what they are about (`kernel::Note`).

use std::sync::Arc;

use crate::kernel::{Actor, By, Origin, Result, TenantId, Time, Uuid, async_trait};

/// So many entries are read at once.
const SHOWN: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Counts up; who reads on names the last one.
    pub number: i64,
    pub at: Time,
    pub origin: Origin,
    pub action: String,
    /// As `kind:id`, or empty.
    pub object: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// The entries name people by id. These are their names, as long as the
    /// accounts exist.
    pub by_name: Option<String>,
    pub object_name: Option<String>,
    /// The program it was about, if there was one: `client:id` in `object` or
    /// `after`.
    pub program_name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    /// Only what this person did or what was done to their account.
    pub about: Option<Uuid>,
    /// Only actions that begin so, e.g. `session.`.
    pub action: String,
    /// Only entries before this number.
    pub before: Option<i64>,
}

#[async_trait]
pub trait Store: Send + Sync {
    /// The entries a search finds, the newest first; at most `limit`.
    async fn entries(&self, t: TenantId, s: &Search, limit: i64) -> Result<Vec<Entry>>;
}

pub struct Service {
    pub store: Arc<dyn Store>,
}

impl Service {
    /// What happened in a tenant, and whether there is more before it. For
    /// administrators.
    pub async fn entries(&self, t: TenantId, s: &Search) -> Result<(Vec<Entry>, bool)> {
        let limit = i64::try_from(SHOWN + 1)?;
        let mut found = self.store.entries(t, s, limit).await?;
        let more = found.len() > SHOWN;
        found.truncate(SHOWN);
        Ok((found, more))
    }

    /// The same for somebody about themselves, and nothing else.
    pub async fn own(&self, me: Actor, before: Option<i64>) -> Result<(Vec<Entry>, bool)> {
        let search = Search {
            about: Some(me.id),
            before,
            ..Search::default()
        };
        let (mut found, more) = self.entries(me.tenant, &search).await?;
        for e in &mut found {
            // Where an administrator sits is nobody else's business. Where
            // somebody failed to sign in from is.
            if matches!(e.origin.by, By::Person(id) if id != me.id) {
                e.origin.address.clear();
            }
        }
        Ok((found, more))
    }
}
