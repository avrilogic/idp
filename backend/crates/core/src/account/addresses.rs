//! The addresses of an account. One that is not confirmed is no part of it: it
//! waits beside the account, with the code that was sent to it.

use super::factors::Change;
use super::mailbox::Purpose;
use super::model::clean_email;
use super::{Client, News, Service, SignedIn, Site};
use crate::kernel::{Kind, Result, Uuid, refusal};

impl Service {
    /// Sends a code to a new address and returns its number. It does not say
    /// whether the address belongs to somebody else; confirming it does.
    pub async fn ask_address(
        &self,
        me: &SignedIn,
        site: &Site,
        email: &str,
        client: &Client,
    ) -> Result<Uuid> {
        let account = self.proven(me)?;
        let email = clean_email(email)?;
        account.check_new_address(&email)?;
        let who = Some(me.session.account);
        self.send_code(site, (Purpose::Address, &email), who, client)
            .await
    }

    /// Adds the address that the code was sent to.
    pub async fn confirm_address(
        &self,
        me: &SignedIn,
        (id, code): (Uuid, &str),
        client: &Client,
    ) -> Result<()> {
        let mut account = self.proven(me)?;
        let mailed = self.asked(me.session.tenant, id, Purpose::Address).await?;
        if mailed.account != Some(me.session.account) {
            return Err(refusal(Kind::NotFound, "this code is for another account"));
        }
        self.use_mailed(&mailed, code).await?;
        let ends = account.add_address((self.new_id)(), &mailed.email, (self.now)())?;
        self.spend(&mailed).await?;
        let change = Change {
            account,
            ends,
            action: "address.add",
            which: (None, None),
            news: Some(News::AddressAdded(mailed.email)),
        };
        self.apply(me, change, client).await
    }

    pub async fn set_primary_address(
        &self,
        me: &SignedIn,
        id: Uuid,
        client: &Client,
    ) -> Result<()> {
        let mut account = self.proven(me)?;
        let ends = account.set_primary_address(id)?;
        let news = News::PrimaryAddress(account.email().to_owned());
        let change = Change {
            account,
            ends,
            action: "address.set_primary",
            which: (None, Some(format!("address:{id}"))),
            news: Some(news),
        };
        self.apply(me, change, client).await
    }

    /// Chooses where mails go that do not go to every address.
    pub async fn set_mail_address(&self, me: &SignedIn, id: Uuid, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let ends = account.set_mail_address(id)?;
        let news = News::MailAddress(account.reader().address);
        let change = Change {
            account,
            ends,
            action: "address.set_mail",
            which: (None, Some(format!("address:{id}"))),
            news: Some(news),
        };
        self.apply(me, change, client).await
    }

    /// Chooses the address that a program knows; None: the primary one. The mails
    /// of the program go there from now on.
    pub async fn set_program_address(
        &self,
        me: &SignedIn,
        program: &str,
        id: Option<Uuid>,
        client: &Client,
    ) -> Result<()> {
        let mut account = self.proven(me)?;
        let follow = self.store.that_follow_addresses(me.actor()).await?;
        let (_, name) = follow
            .into_iter()
            .find(|(id, _)| id == program)
            .ok_or_else(|| {
                let text = "you do not use such a program, or it knows its people by their address";
                refusal(Kind::NotFound, text)
            })?;
        let ends = account.set_program_address(program, id)?;
        let to = id.map_or("primary".to_owned(), |id| format!("address:{id}"));
        let news = News::ProgramAddress(name, account.email_for(program).to_owned());
        let change = Change {
            account,
            ends,
            action: "address.set_program",
            which: (None, Some(format!("client:{program} {to}"))),
            news: Some(news),
        };
        self.apply(me, change, client).await
    }

    /// Chooses one address for the mails and for every program that follows and
    /// that they use now. One that comes later knows the primary one again.
    pub async fn use_address_everywhere(
        &self,
        me: &SignedIn,
        id: Uuid,
        client: &Client,
    ) -> Result<()> {
        let mut account = self.proven(me)?;
        let follow = self.store.that_follow_addresses(me.actor()).await?;
        let (programs, names): (Vec<_>, Vec<_>) = follow.into_iter().unzip();
        let ends = account.use_address_everywhere(id, &programs)?;
        let email = account.reader().address;
        let news = match names.is_empty() {
            true => News::MailAddress(email),
            false => News::AddressEverywhere(names, email),
        };
        let change = Change {
            account,
            ends,
            action: "address.use_everywhere",
            which: (None, Some(format!("address:{id}"))),
            news: Some(news),
        };
        self.apply(me, change, client).await
    }

    /// Takes an address away. It is told about it, too, and still opens the way
    /// back for a while.
    pub async fn remove_address(&self, me: &SignedIn, id: Uuid, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let to = account.reader();
        let (ends, email) = account.remove_address(id, (self.now)())?;
        let change = Change {
            account,
            ends,
            action: "address.remove",
            which: (Some(format!("address:{id}")), None),
            news: None,
        };
        self.apply(me, change, client).await?;
        let news = News::AddressRemoved(email);
        self.post.tell(me.session.tenant, to, news).await;
        Ok(())
    }
}
