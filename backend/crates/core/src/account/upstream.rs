//! Signing in with an account elsewhere, e.g. at Google, and linking it to one
//! here. An account is found by what it is linked to and never by an address:
//! whoever has the address there need not be who has it here (T9).

use super::attempt::over;
use super::factors::Change;
use super::{
    Attempt, Challenge, Client, Entered, First, Link, Method, News, Service, SignedIn, Site,
    Vouched,
};
use crate::kernel::{Result, TenantId, Uuid};

/// How far somebody got who came back from another service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrived {
    /// Their account is here.
    Known(Entered),
    /// No account is linked to it.
    Stranger(Stranger),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stranger {
    /// What they are called there; may be empty.
    pub name: String,
    /// Their address there; may be empty.
    pub email: String,
    /// The service speaks for the address: it needs no code by mail.
    pub certain: bool,
    /// Whether they may open an account with it.
    pub may_join: bool,
}

impl Service {
    /// What people can sign in with besides: id and name.
    pub async fn upstreams(&self, t: TenantId) -> Result<Vec<(Uuid, String)>> {
        self.upstreams.all(t).await
    }

    /// Where to send a browser that signs in with another service.
    pub async fn ask_upstream(
        &self,
        site: &Site,
        who: (Uuid, &str),
        upstream: Uuid,
    ) -> Result<String> {
        let mut attempt = self.attempt(site.tenant, who).await?;
        let (address, asked) = self.upstreams.ask(site, upstream, attempt.id).await?;
        attempt.challenge = Some(Challenge::Upstream(asked));
        self.store.save_attempt(&attempt).await?;
        Ok(address)
    }

    /// Signs in whoever came back with a code. It stands for the password: a
    /// protected account needs its second factor more.
    pub async fn try_upstream(
        &self,
        site: &Site,
        who: (Uuid, &str),
        code: &str,
        replaces: Option<&str>,
        client: &Client,
    ) -> Result<Arrived> {
        let t = site.tenant;
        let mut attempt = self.attempt(t, who).await?;
        let vouched = self.vouched(site, &mut attempt, code).await?;
        let found = self
            .store
            .by_upstream(t, vouched.upstream, &vouched.subject);
        let Some(account) = found.await? else {
            let stranger = self.stranger(site, &vouched).await?;
            attempt.challenge = Some(Challenge::Newcomer(vouched));
            self.store.save_attempt(&attempt).await?;
            return Ok(Arrived::Stranger(stranger));
        };
        account.check_open()?;
        if account.protected() {
            let link = account.link(vouched.upstream, &vouched.subject);
            attempt.first = Some(First {
                account: account.data().id,
                at: (self.now)(),
                link: Some(link.ok_or_else(over)?.id),
            });
            self.store.save_attempt(&attempt).await?;
            return Ok(Arrived::Known(Entered::missing(&account)));
        }
        let before = self.before(t, replaces).await?;
        let token = self
            .enter_with(&attempt, account, Method::Upstream, before, client)
            .await?;
        Ok(Arrived::Known(Entered::In(token)))
    }

    /// Who the other service says it is. The question is used up.
    async fn vouched(&self, site: &Site, attempt: &mut Attempt, code: &str) -> Result<Vouched> {
        let Some(Challenge::Upstream(asked)) = attempt.challenge.take() else {
            return Err(over());
        };
        self.store.save_attempt(attempt).await?;
        self.upstreams.read(site, &asked, code).await
    }

    async fn stranger(&self, site: &Site, v: &Vouched) -> Result<Stranger> {
        let invited = match &v.email {
            Some(email) if !site.open_sign_up => {
                let all = self.invitations(site.tenant).await?;
                all.iter().any(|i| i.email == *email)
            }
            _ => false,
        };
        Ok(Stranger {
            name: v.name.clone(),
            email: v.shown.clone(),
            certain: v.email.is_some(),
            may_join: site.open_sign_up || invited,
        })
    }

    /// Where to send a signed-in browser to link an account elsewhere.
    pub async fn ask_link(&self, me: &SignedIn, site: &Site, upstream: Uuid) -> Result<String> {
        self.proven(me)?;
        // It belongs to the session, so nobody can finish it for somebody else.
        let (session, id) = (me.session.token_hash.clone(), (self.new_id)());
        let mut attempt = Attempt::new(site.tenant, id, session, (self.now)());
        let (address, asked) = self.upstreams.ask(site, upstream, id).await?;
        attempt.challenge = Some(Challenge::Upstream(asked));
        self.store.begin_attempt(&attempt).await?;
        Ok(address)
    }

    /// Links what the browser came back with.
    pub async fn add_link(
        &self,
        me: &SignedIn,
        site: &Site,
        (question, code): (Uuid, &str),
        client: &Client,
    ) -> Result<()> {
        let mut account = self.proven(me)?;
        let attempt = self.store.take_attempt(site.tenant, question).await?;
        let attempt = attempt.ok_or_else(over)?;
        let now = (self.now)();
        attempt.check(&me.session.token_hash, now)?;
        let Some(Challenge::Upstream(asked)) = attempt.challenge else {
            return Err(over());
        };
        let v = self.upstreams.read(site, &asked, code).await?;
        let news = News::Linked(self.called(site.tenant, v.upstream, &v.shown).await?);
        let change = Change {
            ends: account.add_link(self.new_link(v))?,
            account,
            action: "upstream.link",
            which: (None, None),
            news: Some(news),
        };
        self.apply(me, change, client).await
    }

    pub async fn remove_link(&self, me: &SignedIn, id: Uuid, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let (ends, link) = account.remove_link(id, me.session.id)?;
        let t = me.session.tenant;
        let news = News::Unlinked(self.called(t, link.upstream, &link.shown).await?);
        let change = Change {
            account,
            ends,
            action: "upstream.unlink",
            which: (Some(format!("link:{id}")), None),
            news: Some(news),
        };
        self.apply(me, change, client).await
    }

    pub(super) fn new_link(&self, v: Vouched) -> Link {
        Link {
            id: (self.new_id)(),
            upstream: v.upstream,
            subject: v.subject,
            shown: v.shown,
            created_at: (self.now)(),
        }
    }

    /// E.g. "Google (ada@gmail.com)".
    async fn called(&self, t: TenantId, upstream: Uuid, shown: &str) -> Result<String> {
        let all = self.upstreams.all(t).await?;
        let name = all.into_iter().find(|(id, _)| *id == upstream);
        let name = name.map_or_else(|| "another service".to_owned(), |(_, name)| name);
        Ok(match shown {
            "" => name,
            shown => format!("{name} ({shown})"),
        })
    }
}
