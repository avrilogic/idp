//! Connects an account that somebody has in a program with one here, and parts
//! them again: what the program asks for is known to one module, the accounts to
//! another.

pub mod rpc;

use std::net::IpAddr;
use std::sync::Arc;

use http::HeaderMap;
use idp_core::account::{self, Client, Moving, Newcomer, News, Offered, Place};
use idp_core::kernel::{Error, Kind, Result, Uuid, refusal};
use idp_core::provider::{self, Moved, Purpose, Site, Visitor, Waits};
use tokio::time::Instant;

use crate::account::rpc::{Handler as Browsers, on_the_beat};
use crate::visitor_of;

#[derive(Clone)]
pub struct Moves {
    pub provider: Arc<provider::Service>,
    pub accounts: Arc<account::Service>,
    pub browsers: Browsers,
}

/// Where a call comes from.
pub struct From<'a> {
    pub site: &'a Site,
    pub home: &'a account::Site,
    pub headers: &'a HeaderMap,
    pub peer: Option<IpAddr>,
}

/// What the page shows.
pub struct Look {
    pub waits: Waits,
    pub purpose: Purpose,
    /// Address and name of whoever is signed in.
    pub me: Option<(String, String)>,
}

fn over() -> Error {
    refusal(
        Kind::NotFound,
        "this took too long; go back to the program and begin again",
    )
}

impl Look {
    /// What the program says about an account that comes here.
    pub fn moved(&self) -> Option<Moved> {
        match &self.purpose {
            Purpose::Move(moved) => Some(moved.clone()),
            Purpose::Separate => None,
        }
    }
}

impl Moves {
    async fn who(&self, from: &From<'_>) -> Result<(Visitor, Option<(String, String)>)> {
        // Without the cookie no request is this browser's.
        self.browsers.browser_of(from.headers).ok_or_else(over)?;
        let visit = self
            .browsers
            .visit(from.headers, from.peer, from.site.tenant)
            .await?;
        let me = visit.me.as_ref().map(|me| {
            let a = &me.account;
            (a.email().to_owned(), a.data().name.clone())
        });
        Ok((visitor_of(visit), me))
    }

    fn client(&self, from: &From<'_>) -> Client {
        self.browsers.client(from.headers, from.peer)
    }

    pub async fn look(&self, from: &From<'_>, request: &str) -> Result<Look> {
        let (who, me) = self.who(from).await?;
        let waits = self.provider.waits(from.site, &who, request).await?;
        let mut waits = waits.ok_or_else(over)?;
        let purpose = waits.purpose.take().ok_or_else(over)?;
        Ok(Look { waits, purpose, me })
    }

    async fn moved(&self, from: &From<'_>, request: &str) -> Result<(Waits, Moved)> {
        let look = self.look(from, request).await?;
        match look.purpose {
            Purpose::Move(moved) => Ok((look.waits, moved)),
            Purpose::Separate => Err(over()),
        }
    }

    pub async fn ask_code(&self, from: &From<'_>, request: &str) -> Result<Uuid> {
        let (_, moved) = self.moved(from, request).await?;
        if moved.email.is_empty() {
            return Err(refusal(
                Kind::Precondition,
                "the program did not say which address the account has; open one here first",
            ));
        }
        let (client, who) = (self.client(from), Newcomer::Moving(&moved.email));
        self.accounts.ask_to_join(from.home, who, &client).await
    }

    /// Opens an account for somebody who has none, and says yes for it at once.
    pub async fn move_in(
        &self,
        from: &From<'_>,
        request: &str,
        sent: (Uuid, &str),
        (name, with): (&str, Moving<'_>),
    ) -> Result<String> {
        let start = Instant::now();
        let done = self.moving_in(from, request, sent, (name, with)).await;
        if done.is_err() {
            on_the_beat(start).await;
        }
        done
    }

    /// With a password as it was typed: the one from the program, or a new one.
    async fn with_password(
        &self,
        from: &From<'_>,
        request: &str,
        sent: (Uuid, &str),
        (name, password, same): (&str, &str, bool),
    ) -> Result<String> {
        let with = match same {
            true => Moving::Same(password),
            false => Moving::New(password),
        };
        self.move_in(from, request, sent, (name, with)).await
    }

    async fn moving_in(
        &self,
        from: &From<'_>,
        request: &str,
        sent: (Uuid, &str),
        opens: (&str, Moving<'_>),
    ) -> Result<String> {
        let (waits, moved) = self.moved(from, request).await?;
        let program = waits.client.data();
        let offered = Offered {
            program: Place {
                id: &program.id,
                name: &program.name,
            },
            email: &moved.email,
            hash: waits.hash.as_deref(),
        };
        let client = self.client(from);
        let made = self
            .accounts
            .move_in(from.home, sent, offered, opens, &client);
        let account = made.await?;
        let (who, _) = self.who(from).await?;
        let yes = self.provider.agreed(from.site, &who, request, account);
        self.tell(from.site, account, yes.await?).await?;
        Ok(moved.email.trim().to_lowercase())
    }

    pub async fn agree(&self, from: &From<'_>, request: &str) -> Result<()> {
        let (who, _) = self.who(from).await?;
        let login = who.login.as_ref().map(|l| l.account);
        let yes = self.provider.agree(from.site, &who, request).await?;
        match login {
            Some(account) => self.tell(from.site, account, yes).await,
            None => Ok(()),
        }
    }

    /// Before the program has its code: the mail does not depend on it (T38).
    async fn tell(
        &self,
        site: &Site,
        account: Uuid,
        (client, purpose): (provider::Client, Purpose),
    ) -> Result<()> {
        let name = client.data().name.clone();
        let news = match purpose {
            Purpose::Move(_) => News::MovedIn(name),
            Purpose::Separate => News::MovesOut(name),
        };
        self.accounts.tell_person(site.tenant, account, news).await
    }
}
