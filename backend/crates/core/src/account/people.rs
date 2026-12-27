use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::model::clean_email;
use super::{Account, Codes, Duties, FirstKey, Passkeys, Post, Secrets, Store, Upstreams};
use crate::kernel::{Clock, Error, Ids, Kind, Origin, Result, TenantId, Time, Uuid, refusal};

/// What the service works with.
pub struct Parts {
    pub store: Arc<dyn Store>,
    pub secrets: Arc<dyn Secrets>,
    pub passkeys: Arc<dyn Passkeys>,
    pub upstreams: Arc<dyn Upstreams>,
    pub codes: Arc<dyn Codes>,
    pub post: Arc<dyn Post>,
    pub duties: Arc<dyn Duties>,
    pub now: Clock,
    pub new_id: Ids,
}

/// The use cases of accounts, of signing in (`signin.rs`) and of what people
/// sign in with (`factors.rs`).
pub struct Service {
    pub(super) store: Arc<dyn Store>,
    pub(super) secrets: Arc<dyn Secrets>,
    pub(super) passkeys: Arc<dyn Passkeys>,
    pub(super) upstreams: Arc<dyn Upstreams>,
    pub(super) codes: Arc<dyn Codes>,
    pub(super) post: Arc<dyn Post>,
    pub(super) duties: Arc<dyn Duties>,
    pub(super) now: Clock,
    pub(super) new_id: Ids,
    /// Checked where there is no password to check, so that it takes as long.
    pub(super) decoy: String,
    /// When administrators heard that typing pauses in a program.
    pub(super) told: Mutex<HashMap<(TenantId, String), Time>>,
}

impl Service {
    pub async fn new(p: Parts) -> Result<Service> {
        let decoy = p.secrets.hash_password(&p.secrets.new_password()).await?;
        Ok(Service {
            store: p.store,
            secrets: p.secrets,
            passkeys: p.passkeys,
            upstreams: p.upstreams,
            codes: p.codes,
            post: p.post,
            duties: p.duties,
            now: p.now,
            new_id: p.new_id,
            decoy,
            told: Mutex::default(),
        })
    }

    /// Adds an account and returns its first password.
    pub async fn create(
        &self,
        t: TenantId,
        origin: &Origin,
        email: &str,
        name: &str,
        admin: bool,
    ) -> Result<(Account, String)> {
        let password = self.secrets.new_password();
        let hash = self.secrets.hash_password(&password).await?;
        let ids = ((self.new_id)(), (self.new_id)());
        let now = (self.now)();
        let key = FirstKey::Password(hash);
        let a = Account::new(t, ids, email, name, admin, key, now)?;
        let mut note = origin.note(now, "account.create", "account", a.data().id);
        note.after = admin.then(|| "admin".to_owned());
        self.store.insert(&a, &note).await?;
        Ok((a, password))
    }

    pub async fn by_id(&self, t: TenantId, id: Uuid) -> Result<Option<Account>> {
        self.store.by_id(t, id).await
    }

    /// The account with a confirmed address, for the command line.
    pub async fn find(&self, t: TenantId, email: &str) -> Result<Account> {
        let email = clean_email(email)?;
        let found = self.store.by_email(t, &email, &[]).await?;
        let found = found.ok_or_else(|| {
            refusal(
                Kind::NotFound,
                format!("there is no account with the address {email}"),
            )
        })?;
        Ok(found.account)
    }

    /// Drops what is over and does what has become due. Runs once a minute.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.store.tidy(t, (self.now)()).await?;
        self.do_what_is_due(t).await
    }
}

/// The refusal of a call without a session.
pub(super) fn sign_in_first() -> Error {
    refusal(Kind::Unauthenticated, "please sign in")
}
