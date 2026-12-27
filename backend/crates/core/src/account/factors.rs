//! What a signed-in person changes about how they sign in. Being signed in is
//! not enough for it (`SignedIn::proved`), and every change is told by mail.

use super::attempt::over;
use super::{
    Account, App, Attempt, Challenge, Client, Ends, NewApp, News, Passkey, RECOVERY_CODES, Service,
    SignedIn, Site,
};
use crate::kernel::{Error, Kind, Result, Uuid, refusal};

pub(super) fn prove_again() -> Error {
    refusal(Kind::Unproven, "please confirm that it is you")
}

/// A change that is ready to be saved.
pub(super) struct Change {
    pub account: Account,
    pub ends: Ends,
    pub action: &'static str,
    /// Which one it was, if the account has several: a restore has to know.
    pub which: (Option<String>, Option<String>),
    pub news: Option<News>,
}

impl Service {
    pub(super) fn proven(&self, me: &SignedIn) -> Result<Account> {
        if !me.proved((self.now)()) {
            return Err(prove_again());
        }
        Ok(me.account.clone())
    }

    pub(super) async fn apply(&self, me: &SignedIn, change: Change, client: &Client) -> Result<()> {
        let id = me.session.account;
        let mut note = self.note(me, client, change.action, "account", id);
        (note.before, note.after) = change.which;
        let account = &change.account;
        self.store.save(account, change.ends, &note).await?;
        if let Some(news) = change.news {
            let to = account.confirmed_emails();
            self.post.tell(me.session.tenant, to, news).await;
        }
        Ok(())
    }

    /// Sets a new password and ends every other session.
    pub async fn set_password(&self, me: &SignedIn, new: &str, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        account.check_new_password(new)?;
        let hash = self.secrets.hash_password(new).await?;
        let ends = account.set_password(hash, me.session.id, (self.now)())?;
        let change = Change {
            account,
            ends,
            action: "password.set",
            which: (None, None),
            news: Some(News::PasswordChanged),
        };
        self.apply(me, change, client).await
    }

    pub async fn remove_password(&self, me: &SignedIn, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let change = Change {
            ends: account.remove_password(me.session.id)?,
            account,
            action: "password.remove",
            which: (None, None),
            news: Some(News::PasswordRemoved),
        };
        self.apply(me, change, client).await
    }

    /// Asks the device for a new passkey; returns the number of the question
    /// and the question itself.
    pub async fn ask_new_passkey(&self, me: &SignedIn, site: &Site) -> Result<(Uuid, String)> {
        let account = self.proven(me)?;
        let (question, asked) = self.passkeys.ask_new(site, &account)?;
        // It belongs to the session, as one for signing in does to the browser.
        let (session, id) = (me.session.token_hash.clone(), (self.new_id)());
        let mut attempt = Attempt::new(me.session.tenant, id, session, (self.now)());
        attempt.challenge = Some(Challenge::New(asked));
        self.store.begin_attempt(&attempt).await?;
        Ok((id, question))
    }

    /// Adds the passkey that a device answered with. Returns the recovery
    /// codes if the account is protected only now.
    pub async fn add_passkey(
        &self,
        me: &SignedIn,
        site: &Site,
        (question, answer): (Uuid, &str),
        name: &str,
        client: &Client,
    ) -> Result<Vec<String>> {
        let account = self.proven(me)?;
        let t = me.session.tenant;
        let attempt = self.store.take_attempt(t, question).await?;
        let attempt = attempt.ok_or_else(over)?;
        let now = (self.now)();
        attempt.check(&me.session.token_hash, now)?;
        let Some(Challenge::New(asked)) = attempt.challenge else {
            return Err(over());
        };
        let read = self.passkeys.read_new(site, &asked, answer)?;
        let (credential_id, credential) = read.ok_or_else(|| {
            refusal(
                Kind::Invalid,
                "this answer of the device does not count; try again",
            )
        })?;
        let new = Passkey {
            id: (self.new_id)(),
            credential_id,
            credential,
            name: name.to_owned(),
            created_at: now,
            used_at: None,
        };
        let news = News::PasskeyAdded(new.name.trim().to_owned());
        self.protect(
            me,
            account,
            client,
            ("passkey.add", news),
            |a, codes, session| a.add_passkey(new, codes, session),
        )
        .await
    }

    pub async fn rename_passkey(
        &self,
        me: &SignedIn,
        id: Uuid,
        name: &str,
        client: &Client,
    ) -> Result<()> {
        let mut account = me.account.clone();
        let change = Change {
            ends: account.rename_passkey(id, name)?,
            account,
            action: "passkey.rename",
            which: (None, None),
            news: None,
        };
        self.apply(me, change, client).await
    }

    pub async fn remove_passkey(&self, me: &SignedIn, id: Uuid, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let (ends, name) = account.remove_passkey(id, me.session.id)?;
        let change = Change {
            account,
            ends,
            action: "passkey.remove",
            which: (Some(format!("passkey:{id}")), None),
            news: Some(News::PasskeyRemoved(name)),
        };
        self.apply(me, change, client).await
    }

    /// A seed for an app. Nothing is stored until a code shows that the app
    /// has it.
    pub fn new_app(&self, me: &SignedIn, site: &Site) -> Result<NewApp> {
        let account = self.proven(me)?;
        self.codes.new_app(site, account.email())
    }

    /// Takes the app that has this seed. Returns the recovery codes if the
    /// account is protected only now.
    pub async fn add_app(
        &self,
        me: &SignedIn,
        (secret, code): (&str, &str),
        client: &Client,
    ) -> Result<Vec<String>> {
        let account = self.proven(me)?;
        let seed = self.codes.seed(secret).ok_or_else(over)?;
        let now = (self.now)();
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let Some(step) = self.codes.step(&seed, &code, now) else {
            return Err(refusal(
                Kind::Invalid,
                "this code is wrong; check that the phone's clock is right, and take the next code",
            ));
        };
        let app = App {
            seed,
            added_at: now,
            last_step: step,
        };
        self.protect(
            me,
            account,
            client,
            ("app.add", News::AppAdded),
            |a, codes, session| a.set_app(app, codes, session),
        )
        .await
    }

    pub async fn remove_app(&self, me: &SignedIn, client: &Client) -> Result<()> {
        let mut account = self.proven(me)?;
        let change = Change {
            ends: account.remove_app(me.session.id)?,
            account,
            action: "app.remove",
            which: (None, None),
            news: Some(News::AppRemoved),
        };
        self.apply(me, change, client).await
    }

    /// New codes for the drawer. The old ones count no more.
    pub async fn new_recovery_codes(&self, me: &SignedIn, client: &Client) -> Result<Vec<String>> {
        let mut account = self.proven(me)?;
        let (codes, hashes) = self.new_codes();
        let change = Change {
            ends: account.set_recovery(hashes)?,
            account,
            action: "recovery.new",
            which: (None, None),
            news: Some(News::RecoveryCodesNew),
        };
        self.apply(me, change, client).await?;
        Ok(codes)
    }

    /// Adds a factor, and recovery codes with the first one; returns those.
    async fn protect(
        &self,
        me: &SignedIn,
        mut account: Account,
        client: &Client,
        (action, news): (&'static str, News),
        add: impl FnOnce(&mut Account, Vec<Vec<u8>>, Uuid) -> Result<Ends> + Send,
    ) -> Result<Vec<String>> {
        let first = !account.protected();
        let (codes, hashes) = self.new_codes();
        let change = Change {
            ends: add(&mut account, hashes, me.session.id)?,
            account,
            action,
            which: (None, None),
            news: Some(news),
        };
        self.apply(me, change, client).await?;
        Ok(if first { codes } else { vec![] })
    }

    /// New recovery codes and their hashes.
    fn new_codes(&self) -> (Vec<String>, Vec<Vec<u8>>) {
        let new = || self.secrets.new_recovery_code();
        let codes: Vec<String> = std::iter::repeat_with(new).take(RECOVERY_CODES).collect();
        let hashes = codes.iter().map(|c| self.secrets.hash(c)).collect();
        (codes, hashes)
    }
}
