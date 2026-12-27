//! The way back for somebody who cannot sign in, and leaving. The mailbox is
//! the weakest key, so what it opens depends on the account
//! (docu/accounts.md, "Recovery").

use super::limits::Verdict;
use super::mailbox::{Purpose, Secret};
use super::model::{Way, clean_email, no_mail_opens};
use super::{Account, Client, Ends, Found, Letter, Mailed, News, Service, SignedIn, Site};
use crate::kernel::{Error, Kind, Note, Origin, Result, TenantId, Uuid, refusal};

/// What a link opens, for the page behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayBack {
    pub email: String,
    /// The link alone is not enough: a recovery code or one of the app, too.
    pub needs_code: bool,
}

pub(super) fn no_link() -> Error {
    refusal(
        Kind::NotFound,
        "this link does not count any more; ask for a new one",
    )
}

impl Service {
    /// Sends a link to an address, if it belongs to an account that can be
    /// opened by one. The answer is the same if not; only the mail tells.
    pub async fn ask_way_back(&self, site: &Site, email: &str, client: &Client) -> Result<()> {
        let (t, email) = (site.tenant, clean_email(email)?);
        self.post.ready().await?;
        let found = self.store.by_email(t, &email, &[]).await?;
        let now = (self.now)();
        let account = found.map(|f| f.account);
        let account = account.filter(|a| a.found_by(&email, now));
        let token = self.secrets.new_token();
        let secret = (Purpose::Recovery, Secret::Link(self.secrets.hash(&token)));
        let id = account.as_ref().map(|a| a.data().id);
        let mailed = self.mailed(t, secret, &email, id, client);
        self.keep(&mailed).await?;
        let Some(account) = account else {
            return Ok(());
        };
        let letter = match self.way_back(&account).await {
            Ok(_) => Letter::WayBack(format!("{}/recover#{token}", site.origin)),
            Err(closed) => Letter::NoWayBack(closed.to_string()),
        };
        self.post.send(site, &email, letter).await
    }

    /// What opens the account besides the mailbox, if a mail does at all.
    async fn way_back(&self, a: &Account) -> Result<Way> {
        let way = a.way_back()?;
        match self.administrative(a).await? {
            true => Err(no_mail_opens()),
            false => Ok(way),
        }
    }

    async fn link(&self, t: TenantId, token: &str) -> Result<(Mailed, Found)> {
        let link = self.store.link(t, &self.secrets.hash(token)).await?;
        let link = link.filter(|m| m.purpose == Purpose::Recovery && m.alive((self.now)()));
        let link = link.ok_or_else(no_link)?;
        // The address may have been removed since.
        let found = self.store.by_email(t, &link.email, &[]).await?;
        let now = (self.now)();
        let found = found.filter(|f| {
            Some(f.account.data().id) == link.account && f.account.found_by(&link.email, now)
        });
        Ok((link, found.ok_or_else(no_link)?))
    }

    /// What a link is good for. Looking at it does not use it up: mail
    /// scanners do that.
    pub async fn look_at_link(&self, t: TenantId, token: &str) -> Result<WayBack> {
        let (link, found) = self.link(t, token).await?;
        Ok(WayBack {
            email: link.email,
            needs_code: self.way_back(&found.account).await? == Way::MailAndCode,
        })
    }

    /// Sets a new password with a link, and ends every session. A protected
    /// account needs a code besides; neither its password nor a provider can
    /// stand in for it, or the mailbox would be the second factor.
    pub async fn come_back(
        &self,
        t: TenantId,
        (token, code): (&str, &str),
        new: &str,
        client: &Client,
    ) -> Result<()> {
        let (link, found) = self.link(t, token).await?;
        let way = self.way_back(&found.account).await?;
        found.account.check_new_password(new)?;
        let mut account = found.account.clone();
        if way == Way::MailAndCode {
            self.code_beside(&mut account, &found, code, client).await?;
        }
        let hash = self.secrets.hash_password(new).await?;
        let ends = account.recover(&link.email, hash, (self.now)())?;
        account.as_one_change(found.account.data().version);
        self.spend(&link).await.map_err(|_| no_link())?;
        let id = account.data().id;
        let origin = Origin::person(id, &client.address);
        let mut note = self.about(&origin, "account.recover", id);
        note.after = Some(format!("address:{}", account.address(&link.email)?));
        self.store.save(&account, ends, &note).await?;
        // Also to those that are gone now.
        let to = found.account.confirmed_emails();
        self.post.tell(t, to, News::CameBack).await;
        Ok(())
    }

    /// Checks a code under the same limits as at the sign-in.
    async fn code_beside(
        &self,
        account: &mut Account,
        found: &Found,
        code: &str,
        client: &Client,
    ) -> Result<()> {
        let t = account.data().tenant;
        let guess = self.guess(t, "", Some(found), &[], client, None);
        let tally = self.counted(&guess).await?;
        let used = match tally.verdict() {
            Verdict::Check => self.use_code(account, code),
            _ => None,
        };
        if used.is_none() {
            self.was_wrong(tally, account).await;
            self.refused(t, Some(account.data().id), client).await?;
            return Err(refusal(
                Kind::Invalid,
                "this code is wrong or was used already",
            ));
        }
        self.store.take_back(&guess).await
    }

    /// An administrator will take away what somebody signs in with, because
    /// they have lost it. Not at once: the owner is told, and can stop it.
    /// `email` is the address that stays.
    pub async fn plan_reset(
        &self,
        t: TenantId,
        by: &Origin,
        who: super::admin::Read,
        email: &str,
    ) -> Result<()> {
        super::admin::not_oneself(by, who.0)?;
        let mut a = self.unchanged(t, who).await?;
        let at = a.plan_reset(email, (self.now)())?;
        let mut note = self.about(by, "account.plan_reset", who.0);
        note.after = a.data().reset_to.map(|id| format!("address:{id}"));
        self.store.save(&a, Ends::Nothing, &note).await?;
        let to = a.confirmed_emails();
        self.post.tell(t, to, News::ResetPlanned(at)).await;
        Ok(())
    }

    pub async fn stop_reset(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let a = self.person(t, id).await?;
        self.keep_factors(a, by).await
    }

    /// The owner stops a reset.
    pub async fn stop_my_reset(&self, me: &SignedIn, client: &Client) -> Result<()> {
        let a = self.proven(me)?;
        self.keep_factors(a, &me.origin(client)).await
    }

    async fn keep_factors(&self, mut a: Account, by: &Origin) -> Result<()> {
        a.stop_reset()?;
        let note = self.about(by, "account.stop_reset", a.data().id);
        self.store.save(&a, Ends::Nothing, &note).await?;
        let (t, to) = (a.data().tenant, a.confirmed_emails());
        self.post.tell(t, to, News::ResetStopped).await;
        Ok(())
    }

    /// Takes away everything somebody signs in with and returns a new password.
    /// Of the addresses, this one stays.
    /// Only for the command line: whoever has the machine needs no delay.
    pub async fn start_over(&self, t: TenantId, by: &Origin, email: &str) -> Result<String> {
        let mut a = self.find(t, email).await?;
        let (id, to, email) = (a.data().id, a.confirmed_emails(), clean_email(email)?);
        let password = self.secrets.new_password();
        let hash = self.secrets.hash_password(&password).await?;
        let ends = a.start_over(&email, hash, (self.now)())?;
        let mut note = self.about(by, "account.start_over", id);
        note.after = Some(format!("address:{}", a.address(&email)?));
        self.store.save(&a, ends, &note).await?;
        self.post.tell(t, to, News::Reset).await;
        Ok(password)
    }

    /// Closes an account for good. For 30 days an administrator can bring it
    /// back.
    pub async fn remove_person(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        super::admin::not_oneself(by, id)?;
        let a = self.person(t, id).await?;
        self.leave(a, by).await
    }

    /// The owner leaves.
    pub async fn remove_me(&self, me: &SignedIn, client: &Client) -> Result<()> {
        let a = self.proven(me)?;
        if a.data().admin {
            return Err(refusal(
                Kind::Precondition,
                "an administrator cannot leave: another one has to take the right from you first",
            ));
        }
        self.leave(a, &me.origin(client)).await
    }

    async fn leave(&self, mut a: Account, by: &Origin) -> Result<()> {
        let ends = a.leave((self.now)())?;
        let note = self.about(by, "account.leave", a.data().id);
        self.store.save(&a, ends, &note).await?;
        let (t, to) = (a.data().tenant, a.confirmed_emails());
        self.post.tell(t, to, News::Leaving).await;
        Ok(())
    }

    pub async fn bring_back(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let mut a = self.person(t, id).await?;
        a.bring_back()?;
        let note = self.about(by, "account.bring_back", id);
        self.store.save(&a, Ends::Nothing, &note).await
    }

    /// Does what has become due: resets, and accounts whose 30 days are over.
    pub(super) async fn do_what_is_due(&self, t: TenantId) -> Result<()> {
        let (now, by) = ((self.now)(), Origin::clockwork());
        for id in self.store.with_a_date(t).await? {
            let Some(mut a) = self.store.by_id(t, id).await? else {
                continue;
            };
            let (to, stays) = (a.confirmed_emails(), a.data().reset_to);
            if a.is_over(now) {
                let note: Note = self.about(&by, "account.purge", id);
                self.store.remove(t, id, &note).await?;
            } else if let Some(ends) = a.reset(now) {
                let mut note = self.about(&by, "account.reset", id);
                note.after = stays.map(|id| format!("address:{id}"));
                self.store.save(&a, ends, &note).await?;
                self.post.tell(t, to, News::Reset).await;
            }
        }
        Ok(())
    }
}
