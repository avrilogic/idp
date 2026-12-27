//! What whoever has the machine can do when nobody gets in any more
//! (docu/operations.md, "Emergency"). Every administrator is told of it.

use super::mailbox::{Purpose, Secret};
use super::recovery::no_link;
use super::{Client, Mailed, Method, News, OnMachine, Service};
use crate::kernel::{Duration, Kind, Note, Origin, Result, TenantId, Uuid, refusal};

/// How long the link counts.
pub const EMERGENCY_LENGTH: Duration = Duration::minutes(15);

impl Service {
    /// Returns a token that signs an administrator in, once. They can change
    /// what they sign in with then; administration opens with that.
    pub async fn emergency_link(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<String> {
        let a = self.person(t, id).await?;
        a.check_open()?;
        if !a.data().admin {
            return Err(refusal(
                Kind::Precondition,
                "this link is for administrators only; for others there is `idp account start-over`",
            ));
        }
        let (token, now) = (self.secrets.new_token(), (self.now)());
        let link = Mailed {
            tenant: t,
            id: (self.new_id)(),
            purpose: Purpose::Emergency,
            email: a.email().to_owned(),
            account: Some(id),
            secret: Secret::Link(self.secrets.hash(&token)),
            network: String::new(),
            created_at: now,
            expires_at: now + EMERGENCY_LENGTH,
        };
        // The note first: better one without a link than a link without one.
        let note = self.about(by, "emergency.link", id);
        self.store.note(t, &note).await?;
        self.store.add_mailed(&link).await?;
        self.tell_admins(t, News::OnMachine(OnMachine::Link))
            .await?;
        Ok(token)
    }

    /// Signs somebody in with such a link and uses it up.
    pub async fn try_emergency_link(
        &self,
        t: TenantId,
        who: (Uuid, &str),
        token: &str,
        replaces: Option<&str>,
        client: &Client,
    ) -> Result<String> {
        let attempt = self.attempt(t, who).await?;
        let link = self.store.link(t, &self.secrets.hash(token)).await?;
        let link = link.filter(|m| m.purpose == Purpose::Emergency && m.alive((self.now)()));
        let Some((link, id)) = link.and_then(|m| m.account.map(|id| (m, id))) else {
            self.refused(t, None, client).await?;
            return Err(no_link());
        };
        let account = self.person(t, id).await?;
        account.check_open()?;
        self.spend(&link).await.map_err(|_| no_link())?;
        let before = self.before(t, replaces).await?;
        let entered = self.enter_with(&attempt, account, Method::Emergency, before, client);
        entered.await
    }

    /// Signs everybody out, everywhere.
    pub async fn end_everything(&self, t: TenantId, by: &Origin) -> Result<()> {
        let note = by.note((self.now)(), "emergency.end_sessions", "tenant", t.0);
        self.store.end_everything(t, &note).await?;
        self.tell_admins(t, News::OnMachine(OnMachine::SignedOut))
            .await
    }

    /// Notes that the sealing key changes. The number of the key is no secret.
    pub async fn note_reseal(&self, t: TenantId, by: &Origin, key: &str) -> Result<()> {
        let mut note = by.note((self.now)(), "emergency.reseal", "tenant", t.0);
        note.after = Some(format!("key:{key}"));
        self.store.note(t, &note).await?;
        self.tell_admins(t, News::OnMachine(OnMachine::SealingKey))
            .await
    }

    /// Notes which of two instances writes, or that it goes on alone.
    pub async fn note_instance(&self, t: TenantId, note: &Note, news: Option<News>) -> Result<()> {
        self.store.note(t, note).await?;
        match news {
            Some(news) => self.tell_admins(t, news).await,
            None => Ok(()),
        }
    }

    /// Writes to every administrator, e.g. what was done on the machine.
    pub async fn tell_admins(&self, t: TenantId, news: News) -> Result<()> {
        for id in self.store.admins(t).await? {
            if let Some(a) = self.store.by_id(t, id).await? {
                self.post.tell(t, a.confirmed_emails(), news.clone()).await;
            }
        }
        Ok(())
    }
}
