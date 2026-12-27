//! How an account comes to be, other than by the command line: somebody was
//! invited, or the tenant lets everybody in. Either way it begins with a code
//! that was sent to the address, and there is no account before that code was
//! right. So nobody can prepare one under the address of another (T9).

use super::attempt::over;
use super::mailbox::Purpose;
use super::model::clean_email;
use super::{Account, Challenge, Client, FirstKey, Letter, Method, Service, Site, password};
use crate::kernel::{By, Duration, Error, Kind, Origin, Result, TenantId, Time, Uuid, refusal};

pub const INVITATION_LENGTH: Duration = Duration::days(14);

/// Somebody may open an account with this address.
#[derive(Clone, Debug, PartialEq)]
pub struct Invitation {
    pub tenant: TenantId,
    pub id: Uuid,
    pub token_hash: Vec<u8>,
    pub email: String,
    /// The groups the new account is in.
    pub groups: Vec<Uuid>,
    pub created_by: Uuid,
    pub created_at: Time,
    pub expires_at: Time,
}

/// Who asks for a code to open an account.
#[derive(Clone, Copy, Debug)]
pub enum Newcomer<'a> {
    /// Whoever has the link of an invitation.
    Invited(&'a str),
    /// Anybody, with an address, if the tenant is open.
    Stranger(&'a str),
    /// Somebody whose account in a program has this address.
    Moving(&'a str),
}

/// What somebody opens their account with.
#[derive(Clone, Copy, Debug)]
pub enum With<'a> {
    Password(&'a str),
    /// The attempt in which another service said who they are, the browser it
    /// belongs to, and the token of the session it had.
    Upstream((Uuid, &'a str), Option<&'a str>),
}

/// An account was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub email: String,
    /// The token of the session. With a password, signing in is the next step.
    pub token: Option<String>,
}

fn not_invited() -> Error {
    refusal(
        Kind::NotFound,
        "this invitation does not count any more; ask for a new one",
    )
}

fn closed() -> Error {
    refusal(
        Kind::Forbidden,
        "accounts are by invitation only; ask an administrator for one",
    )
}

impl Service {
    /// Invites somebody by mail. An older invitation for the address counts no
    /// more.
    pub async fn invite(
        &self,
        site: &Site,
        by: &Origin,
        email: &str,
        groups: Vec<Uuid>,
    ) -> Result<()> {
        let By::Person(created_by) = by.by else {
            return Err(closed());
        };
        let email = clean_email(email)?;
        self.post.ready().await?;
        let (token, now) = (self.secrets.new_token(), (self.now)());
        let invitation = Invitation {
            tenant: site.tenant,
            id: (self.new_id)(),
            token_hash: self.secrets.hash(&token),
            email: email.clone(),
            groups,
            created_by,
            created_at: now,
            expires_at: now + INVITATION_LENGTH,
        };
        let note = by.note(now, "invitation.send", "invitation", invitation.id);
        self.store.add_invitation(&invitation, &note).await?;
        let letter = Letter::Invitation(format!("{}/join#{token}", site.origin));
        self.post.send(site, &email, letter).await
    }

    /// The invitations that still count, the newest first.
    pub async fn invitations(&self, t: TenantId) -> Result<Vec<Invitation>> {
        let mut all = self.store.invitations(t).await?;
        all.retain(|i| (self.now)() < i.expires_at);
        Ok(all)
    }

    pub async fn withdraw(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let note = by.note((self.now)(), "invitation.withdraw", "invitation", id);
        self.store.remove_invitation(t, id, &note).await
    }

    /// The invitation a link belongs to.
    pub async fn invitation(&self, t: TenantId, token: &str) -> Result<Invitation> {
        let hash = self.secrets.hash(token);
        let mut all = self.invitations(t).await?.into_iter();
        all.find(|i| i.token_hash == hash).ok_or_else(not_invited)
    }

    /// Sends a code to somebody who wants an account, and returns its number.
    /// It does not say whether the address has one already.
    pub async fn ask_to_join(
        &self,
        site: &Site,
        who: Newcomer<'_>,
        client: &Client,
    ) -> Result<Uuid> {
        let email = match who {
            Newcomer::Invited(token) => self.invitation(site.tenant, token).await?.email,
            Newcomer::Stranger(_) if !site.open_sign_up => return Err(closed()),
            Newcomer::Stranger(email) | Newcomer::Moving(email) => clean_email(email)?,
        };
        self.send_code(site, (Purpose::Join, &email), None, client)
            .await
    }

    /// Says whether a code is right, so that nobody thinks of a password for
    /// nothing. What was right is no try: it is typed once and counts once, when
    /// the account is opened (T10).
    pub async fn check_join_code(&self, t: TenantId, (id, code): (Uuid, &str)) -> Result<()> {
        let mailed = self.asked(t, id, Purpose::Join).await?;
        self.use_mailed(&mailed, code).await?;
        self.store.take_back_try(t, id).await
    }

    /// Opens an account for the address that a code was sent to. Without a code,
    /// for the one that another service speaks for.
    pub async fn join(
        &self,
        site: &Site,
        sent: Option<(Uuid, &str)>,
        (name, with): (&str, With<'_>),
        client: &Client,
    ) -> Result<Joined> {
        let t = site.tenant;
        let attempt = match with {
            With::Password(_) => None,
            With::Upstream(who, _) => Some(self.attempt(t, who).await?),
        };
        let vouched = match attempt.as_ref().map(|a| &a.challenge) {
            Some(Some(Challenge::Newcomer(v))) => Some(v.clone()),
            Some(_) => return Err(over()),
            None => None,
        };
        let mailed = match sent {
            Some((id, code)) => Some((self.asked(t, id, Purpose::Join).await?, code)),
            None => None,
        };
        let certain = vouched.as_ref().and_then(|v| v.email.as_deref());
        let email = mailed.as_ref().map(|(m, _)| m.email.as_str()).or(certain);
        let email = clean_email(email.ok_or_else(over)?)?;
        // Before the code is counted: a password that is not good enough costs
        // no try.
        if let With::Password(new) = with {
            password::check(new, &[name, &email])?;
        }
        if let Some((mailed, code)) = &mailed {
            self.use_mailed(mailed, code).await?;
        }
        let mut all = self.invitations(t).await?.into_iter();
        let groups = match all.find(|i| i.email == email) {
            Some(invitation) => invitation.groups,
            None if site.open_sign_up => vec![],
            None => return Err(not_invited()),
        };
        let (ids, now) = (((self.new_id)(), (self.new_id)()), (self.now)());
        let key = match (with, vouched) {
            (_, Some(v)) => FirstKey::Link(self.new_link(v)),
            (With::Password(new), None) => {
                FirstKey::Password(self.secrets.hash_password(new).await?)
            }
            (With::Upstream(..), None) => return Err(over()),
        };
        let mut a = Account::new(t, ids, &email, name, false, key, now)?;
        a.join_groups(groups);
        if let Some((mailed, _)) = &mailed {
            self.spend(mailed).await?;
        }
        let origin = Origin::person(ids.0, &client.address);
        let note = origin.note(now, "account.join", "account", ids.0);
        self.store.insert(&a, &note).await?;
        let token = match (attempt, with) {
            (None, _) | (_, With::Password(_)) => None,
            (Some(attempt), With::Upstream(_, replaces)) => {
                let before = self.before(t, replaces).await?;
                let entered = self.enter_with(&attempt, a, Method::Upstream, before, client);
                Some(entered.await?)
            }
        };
        Ok(Joined { email, token })
    }
}
