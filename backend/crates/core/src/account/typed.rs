//! Address and password typed in a program instead of here, and an account
//! that moves in from one (docu/services.md). The program sees the password
//! pass. So this is for plain accounts whose owners want it, and for nobody who
//! administers anything (T18).

use super::mailbox::Purpose;
use super::model::{MAX_EMAIL, clean_email};
use super::signin::wrong;
use super::{
    Account, Client, Finish, FirstKey, Guess, Method, News, SESSION_LENGTH, Service, Session,
    SignedIn, Site, password,
};
use crate::kernel::{Actor, Duration, Kind, Origin, Result, TenantId, Uuid, refusal};
use std::collections::hash_map::Entry;

/// Administrators hear once in this time that typing pauses in a program.
const TOLD_AGAIN: Duration = Duration::days(1);

/// The program in which somebody types.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

/// An account that a program hands over.
#[derive(Clone, Copy, Debug)]
pub struct Offered<'a> {
    pub program: Place<'a>,
    pub email: &'a str,
    /// The hash of its password there, if it has one.
    pub hash: Option<&'a str>,
}

/// The password with which it is opened here.
#[derive(Clone, Copy, Debug)]
pub enum Moving<'a> {
    /// The one from the program. Its hash alone would prove nothing: the program
    /// could have made it up (T25).
    Same(&'a str),
    New(&'a str),
}

impl Service {
    /// Whether somebody administers something, here or in a program.
    pub(super) async fn administrative(&self, a: &Account) -> Result<bool> {
        let a = a.data();
        Ok(a.admin || self.duties.administrative(a.tenant, a.id).await?)
    }

    /// Whether the password of this account may be typed in programs.
    async fn may_type(&self, a: &Account) -> Result<bool> {
        let mine = a.check_open().is_ok() && !a.protected() && !a.data().only_here;
        Ok(mine && !self.administrative(a).await?)
    }

    /// Checks address and password, and signs the person in for this program
    /// alone. None: they have to come here themselves, which is said only after
    /// the right password; or typing pauses there, for everybody.
    pub async fn type_password(
        &self,
        t: TenantId,
        place: Place<'_>,
        (email, password): (&str, &str),
        client: &Client,
    ) -> Result<Option<SignedIn>> {
        let typed = email.trim().to_lowercase();
        if typed.len() > MAX_EMAIL {
            return Err(wrong()); // no account has it
        }
        let found = self.store.by_email(t, &typed, &[]).await?;
        let found = found.filter(|f| f.account.known_as(&typed));
        let guess = self.guess(t, &typed, found.as_ref(), &[], client, Some(place));
        let account = found.map(|f| f.account);
        let Some(right) = self
            .passed(&guess, place, account.as_ref(), password)
            .await?
        else {
            return Ok(None);
        };
        let Some(account) = account.filter(|_| right) else {
            self.refused(t, guess.account, client).await?;
            return Err(wrong());
        };
        if !self.may_type(&account).await? {
            self.store.take_back(&guess).await?;
            return Ok(None);
        }
        let now = (self.now)();
        let me = SignedIn {
            session: Session {
                tenant: t,
                id: (self.new_id)(),
                account: account.data().id,
                // Nobody gets the token: this session opens the program and
                // nothing else.
                token_hash: self.secrets.hash(&self.secrets.new_token()),
                created_at: now,
                used_at: now,
                expires_at: now + SESSION_LENGTH,
                signed_in_at: now,
                methods: vec![Method::Password],
                browser: client.browser.clone(),
                address: client.address.clone(),
                only_for: Some(place.id.to_owned()),
            },
            account,
        };
        let network = self.secrets.hash(&format!("typed at {}", client.network));
        let finish = Finish {
            attempt: None,
            browser: &network,
            guess: Some(&guess),
            account: &me.account,
            checked: me.account.data().version,
            session: &me.session,
            replaces: None,
        };
        let mut note = self.note(&me, client, "session.start", "session", me.session.id);
        note.after = Some(format!("{} client:{}", Method::Password.word(), place.id));
        let new = match self.store.finish(&finish, &note).await {
            Err(e) if e.kind() == Some(Kind::Conflict) => {
                // The account changed just now: whatever it is, not here.
                self.store.take_back(&guess).await?;
                return Ok(None);
            }
            done => done?,
        };
        if new {
            let news = News::NewPlace {
                program: place.name.to_owned(),
                at: now,
                browser: client.browser.clone(),
                address: client.address.clone(),
            };
            self.post.tell(t, me.account.confirmed_emails(), news).await;
        }
        Ok(Some(me))
    }

    /// Whether a password that a program passed on is right. None: too many were
    /// wrong there, and nobody looks at one any more (T11).
    async fn passed(
        &self,
        guess: &Guess,
        place: Place<'_>,
        account: Option<&Account>,
        password: &str,
    ) -> Result<Option<bool>> {
        let tally = self.store.count(guess).await?;
        if tally.pauses() {
            self.store.take_back(guess).await?;
            return Ok(None);
        }
        let tally = self.not_too_many(guess, tally).await?;
        let right = self.right_password(guess, tally, account, password).await?;
        if !right && tally.is_last_there() && self.first_today(guess, place) {
            let news = News::TypingPauses(place.name.to_owned());
            self.tell_admins(guess.tenant, news).await?;
        }
        Ok(Some(right))
    }

    /// Whether nobody was told since yesterday that typing pauses in a program.
    /// Somebody who goes on trying makes a pause of every new try.
    fn first_today(&self, guess: &Guess, place: Place<'_>) -> bool {
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        let which = (guess.tenant, place.id.to_owned());
        told.retain(|_, at| guess.at - *at < TOLD_AGAIN);
        match told.entry(which) {
            Entry::Vacant(free) => {
                free.insert(guess.at);
                true
            }
            Entry::Occupied(_) => false,
        }
    }

    /// Changes the password of somebody who is signed in to a program with
    /// `session`. Every other session ends. False: not in a program.
    pub async fn change_password_there(
        &self,
        t: TenantId,
        place: Place<'_>,
        (id, session): (Uuid, Uuid),
        (current, new): (&str, &str),
        client: &Client,
    ) -> Result<bool> {
        let found = self.store.by_id_at(t, id, &[]).await?.ok_or_else(wrong)?;
        if !self.may_type(&found.account).await? {
            return Ok(false);
        }
        // Before the try is counted: one that is not good enough costs none.
        found.account.check_new_password(new)?;
        let guess = self.guess(t, "", Some(&found), &[], client, Some(place));
        let mut account = found.account;
        match self.passed(&guess, place, Some(&account), current).await? {
            None => return Ok(false),
            Some(false) => {
                self.refused(t, Some(id), client).await?;
                return Err(wrong());
            }
            Some(true) => {}
        }
        self.store.take_back(&guess).await?;
        let hash = self.secrets.hash_password(new).await?;
        let ends = account.set_password(hash, session, (self.now)())?;
        let origin = Origin::person(id, &client.address);
        let mut note = self.about(&origin, "password.set", id);
        note.after = Some(format!("client:{}", place.id));
        self.store.save(&account, ends, &note).await?;
        let news = News::PasswordChangedIn(place.name.to_owned());
        self.post.tell(t, account.confirmed_emails(), news).await;
        Ok(true)
    }

    /// Ends a session if it began with a password typed in this program.
    pub async fn end_typed(
        &self,
        t: TenantId,
        account: Uuid,
        (session, client): (Uuid, &str),
        origin: &Origin,
    ) -> Result<bool> {
        let whose = Actor {
            tenant: t,
            id: account,
        };
        let all = self.store.sessions(whose, (self.now)()).await?;
        let there = |s: &Session| s.id == session && s.only_for.as_deref() == Some(client);
        if !all.iter().any(there) {
            return Ok(false);
        }
        self.end_session_of(t, account, session, origin).await?;
        Ok(true)
    }

    /// Says whether the password may be typed in programs that are allowed to
    /// ask for it. Taking that back is what a thief would want, so both need a
    /// proof.
    pub async fn set_only_here(&self, me: &SignedIn, only: bool, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let ends = account.set_only_here(only)?;
        let id = account.data().id;
        let mut note = self.note(me, client, "account.set_only_here", "account", id);
        note.after = Some(if only { "yes" } else { "no" }.to_owned());
        self.store.save(&account, ends, &note).await
    }

    /// Opens an account for somebody who had one in a program: for the address
    /// that a code was sent to. Returns who it is.
    pub async fn move_in(
        &self,
        site: &Site,
        (sent, code): (Uuid, &str),
        offered: Offered<'_>,
        (name, with): (&str, Moving<'_>),
        client: &Client,
    ) -> Result<Uuid> {
        let t = site.tenant;
        let mailed = self.asked(t, sent, Purpose::Join).await?;
        let email = clean_email(offered.email)?;
        if mailed.email != email {
            return Err(refusal(Kind::Conflict, "this code was for another address"));
        }
        if let Moving::New(new) = with {
            password::check(new, &[name, &email])?;
        }
        self.use_mailed(&mailed, code).await?;
        let password = match (with, offered.hash) {
            (Moving::New(new), _) => new,
            (Moving::Same(old), Some(hash)) if self.secrets.fits_foreign(hash, old).await? => old,
            (Moving::Same(_), _) => {
                return Err(refusal(
                    Kind::Unauthenticated,
                    "this is not the password that you have there",
                ));
            }
        };
        let mut all = self.invitations(t).await?.into_iter();
        let groups = all.find(|i| i.email == email).map(|i| i.groups);
        let (ids, now) = (((self.new_id)(), (self.new_id)()), (self.now)());
        // Our own hash of it: what the program sent was only good to compare.
        let key = FirstKey::Password(self.secrets.hash_password(password).await?);
        let mut a = Account::new(t, ids, &email, name, false, key, now)?;
        a.join_groups(groups.unwrap_or_default());
        self.spend(&mailed).await?;
        let origin = Origin::person(ids.0, &client.address);
        let mut note = origin.note(now, "account.join", "account", ids.0);
        note.after = Some(format!("client:{}", offered.program.id));
        self.store.insert(&a, &note).await?;
        Ok(ids.0)
    }

    /// Writes to somebody what happened with their account elsewhere in idp.
    pub async fn tell_person(&self, t: TenantId, account: Uuid, news: News) -> Result<()> {
        if let Some(a) = self.store.by_id(t, account).await? {
            self.post.tell(t, a.confirmed_emails(), news).await;
        }
        Ok(())
    }
}
