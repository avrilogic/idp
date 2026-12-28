//! What works in place of a person: keys for scripts and agents, and apps that
//! are connected over OAuth (docu/accounts.md, "Machines and agents"). None can
//! ever do more than its owner, and none can change that by itself (T32).
//!
//! Programs check keys by themselves: the hashes travel with their rights.

mod connect;
mod key;
mod ports;
#[cfg(test)]
mod tests;
mod token;
mod wish;

use std::sync::Arc;

use crate::kernel::{
    Actor, Admin, Clock, Error, Ids, Kind, Note, Origin, Result, TenantId, Time, Uuid, refusal,
};

pub use connect::{
    Access, Asking, Code, Failure, Look, REFRESHES_AN_HOUR, Redeeming, Refresh, Request, Tokens,
    Trouble,
};
pub use key::{Key, KeyData, LONGEST, Level, Limit, Secret, Wanted};
pub use ports::{
    Action, Added, Document, Documents, News, Pair, Place, Post, Programs, Rotated, Saved, Secrets,
    Store,
};
pub use token::{Sort, read};
pub use wish::{About, MAX_OPEN, NO_LENGTH, Open, Wish};

/// Nobody needs more, and a page still shows them.
const MAX_KEYS: usize = 100;

/// The use cases of keys.
pub struct Service {
    pub store: Arc<dyn Store>,
    pub programs: Arc<dyn Programs>,
    pub documents: Arc<dyn Documents>,
    pub secrets: Arc<dyn Secrets>,
    pub post: Arc<dyn Post>,
    /// In development apps may have an address without TLS.
    pub plain_http: bool,
    pub now: Clock,
    pub new_id: Ids,
}

/// Somebody at the page of their own keys.
#[derive(Clone, Copy, Debug)]
pub struct Owner<'a> {
    pub actor: Actor,
    pub origin: &'a Origin,
    /// They have shown lately that it is them.
    pub proved: bool,
}

/// All that the page of an owner shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Overview {
    pub keys: Vec<Key>,
    pub wishes: Vec<Wish>,
    pub places: Vec<Place>,
}

fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(refusal(Kind::Invalid, text))
}

fn gone() -> Error {
    refusal(Kind::NotFound, "this key is gone; load the page again")
}

impl Owner<'_> {
    /// Whatever opens something needs this (T32). Nobody has to prove anything
    /// to close it.
    fn check_proved(&self) -> Result<()> {
        if self.proved {
            return Ok(());
        }
        Err(refusal(Kind::Unproven, "please confirm that it is you"))
    }

    fn note(&self, at: Time, action: &'static str) -> Note {
        self.origin.note(at, action, "account", self.actor.id)
    }
}

impl Service {
    async fn mine(&self, owner: &Owner<'_>) -> Result<Vec<Key>> {
        self.store
            .of_owner(owner.actor.tenant, owner.actor.id)
            .await
    }

    async fn places(&self, owner: &Owner<'_>) -> Result<Vec<Place>> {
        self.programs
            .places(owner.actor.tenant, owner.actor.id)
            .await
    }

    async fn owned(&self, owner: &Owner<'_>, id: Uuid) -> Result<Key> {
        let found = self.store.key(owner.actor.tenant, id).await?;
        let found = found.filter(|k| k.data().owner == owner.actor.id);
        found.ok_or_else(gone)
    }

    async fn check_room(&self, owner: &Owner<'_>) -> Result<()> {
        if self.mine(owner).await?.len() >= MAX_KEYS {
            let text = format!("at most {MAX_KEYS} keys; end one that you do not need");
            return Err(refusal(Kind::Precondition, text));
        }
        Ok(())
    }

    async fn tell(&self, owner: &Owner<'_>, news: News) {
        self.post
            .tell(owner.actor.tenant, owner.actor.id, news)
            .await;
    }

    pub async fn overview(&self, owner: &Owner<'_>) -> Result<Overview> {
        Ok(Overview {
            keys: self.mine(owner).await?,
            wishes: self
                .store
                .wishes(owner.actor.tenant, owner.actor.id)
                .await?,
            places: self.places(owner).await?,
        })
    }

    /// Makes a key. Its text is known only now.
    pub async fn make(&self, owner: &Owner<'_>, agent: bool, wanted: Wanted) -> Result<String> {
        owner.check_proved()?;
        self.check_room(owner).await?;
        let (now, places) = ((self.now)(), self.places(owner).await?);
        let ids = (owner.actor.tenant, (self.new_id)(), owner.actor.id);
        let mut key = Key::new(ids, (agent, None), wanted, &places, now)?;
        let text = token::write(Sort::Key, ids.1, &self.secrets.new_secret());
        key.begin_with(self.secrets.hash(&text));
        let mut note = owner.note(now, "agent.make");
        note.after = Some(key.words());
        self.store.insert(&key, &note).await?;
        self.tell(owner, News::Made(key.data().name.clone())).await;
        Ok(text)
    }

    /// Changes what a key may do, how it is called, and when it ends.
    pub async fn change(
        &self,
        owner: &Owner<'_>,
        (id, version): (Uuid, i64),
        wanted: Wanted,
    ) -> Result<()> {
        let mut key = self.owned(owner, id).await?;
        key.check_version(version)?;
        let (now, before) = ((self.now)(), key.words());
        let wider = key.change(wanted, &self.places(owner).await?, now)?;
        if wider {
            owner.check_proved()?;
        }
        let mut note = owner.note(now, "agent.change");
        (note.before, note.after) = (Some(before), Some(key.words()));
        let saved = Saved {
            key: &key,
            wish: None,
        };
        self.store.save(&saved, &note).await?;
        if wider {
            self.tell(owner, News::Widened(key.data().name.clone()))
                .await;
        }
        Ok(())
    }

    /// Gives a key a new secret.
    pub async fn renew(
        &self,
        owner: &Owner<'_>,
        (id, version): (Uuid, i64),
        keep: bool,
    ) -> Result<String> {
        owner.check_proved()?;
        let mut key = self.owned(owner, id).await?;
        key.check_version(version)?;
        let now = (self.now)();
        let text = token::write(Sort::Key, id, &self.secrets.new_secret());
        key.renew(self.secrets.hash(&text), keep, now)?;
        let mut note = owner.note(now, "agent.new_secret");
        note.after = Some(key.words());
        let saved = Saved {
            key: &key,
            wish: None,
        };
        self.store.save(&saved, &note).await?;
        let news = News::NewSecret(key.data().name.clone());
        self.tell(owner, news).await;
        Ok(text)
    }

    pub async fn end(&self, owner: &Owner<'_>, id: Uuid) -> Result<()> {
        let key = self.owned(owner, id).await?;
        self.end_it(&key, owner.origin).await
    }

    /// The same by somebody who administers.
    pub async fn end_for(&self, by: &Admin, id: Uuid) -> Result<()> {
        let key = self.store.key(by.tenant, id).await?.ok_or_else(gone)?;
        self.end_it(&key, &by.origin()).await
    }

    async fn end_it(&self, key: &Key, by: &Origin) -> Result<()> {
        let k = key.data();
        let mut note = by.note((self.now)(), "agent.end", "account", k.owner);
        note.before = Some(key.words());
        match self.store.end(k.tenant, k.id, &note).await? {
            true => Ok(()),
            false => Err(gone()),
        }
    }

    pub async fn of_person(&self, by: &Admin, person: Uuid) -> Result<Vec<Key>> {
        self.store.of_owner(by.tenant, person).await
    }

    pub async fn of_program(&self, by: &Admin, program: &str) -> Result<Vec<(Key, String)>> {
        self.store.of_program(by.tenant, program).await
    }

    /// A program says which keys worked there.
    pub async fn used(&self, t: TenantId, program: &str, keys: &[Uuid]) -> Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        self.store.used(t, program, keys, (self.now)()).await
    }

    /// Runs once a minute.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.store.tidy(t, (self.now)()).await
    }
}
