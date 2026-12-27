//! Whether somebody may administer, and the one confirmation that some acts
//! need for themselves, however fresh the sign-in is (FR-022).
//!
//! The reason are programs: an agent that drives the browser of an
//! administrator can click everything, but cannot touch a passkey (T32).

use super::attempt::over;
use super::factors::prove_again;
use super::limits::Verdict;
use super::signin::unknown_passkey;
use super::{
    Account, Act, Attempt, Challenge, Client, Ends, Found, Method, Service, SignedIn, Site,
};
use crate::kernel::{Admin, Kind, Result, Uuid, refusal};

/// What comes out when an administrator wants to do something that has to be
/// confirmed.
#[derive(Clone, Debug, PartialEq)]
pub enum Allowed {
    /// It is confirmed: once, and now.
    Now(Admin),
    /// After this act is confirmed.
    After(Uuid),
}

impl Service {
    /// Lets administrators through who have proved lately that it is them.
    pub fn admin(&self, me: &SignedIn, client: &Client) -> Result<Admin> {
        me.check_right()?;
        if !me.proved_for_right((self.now)()) {
            return Err(prove_again());
        }
        Ok(me.as_admin(client))
    }

    /// Lets administrators do one act: `what` is the whole call, `confirmed`
    /// the number under which they confirmed it.
    pub async fn admin_for(
        &self,
        me: &SignedIn,
        what: &str,
        confirmed: Option<Uuid>,
        client: &Client,
    ) -> Result<Allowed> {
        me.check_right()?;
        let (t, now, what) = (me.session.tenant, (self.now)(), self.secrets.hash(what));
        if let Some(id) = confirmed {
            // Taken away first: of two calls, one gets it.
            let attempt = self.store.take_attempt(t, id).await?;
            let fits = attempt.is_some_and(|a| {
                let mine = a.check(&me.session.token_hash, now).is_ok();
                mine && a.act.is_some_and(|act| act.proved && act.what == what)
            });
            if fits {
                return Ok(Allowed::Now(me.as_admin(client)));
            }
        }
        let (id, session) = ((self.new_id)(), me.session.token_hash.clone());
        let mut attempt = Attempt::new(t, id, session, now);
        attempt.act = Some(Act {
            what,
            proved: false,
        });
        self.store.begin_attempt(&attempt).await?;
        Ok(Allowed::After(id))
    }

    /// The act, if it is this session's and still open.
    async fn act(&self, me: &SignedIn, id: Uuid) -> Result<(Attempt, Act)> {
        let mut attempt = self.store.attempt(me.session.tenant, id).await?;
        let act = attempt.as_mut().and_then(|a| a.act.take());
        let (attempt, act) = attempt.zip(act).ok_or_else(over)?;
        attempt.check(&me.session.token_hash, (self.now)())?;
        Ok((attempt, act))
    }

    /// Asks the device to confirm an act.
    pub async fn ask_act(&self, me: &SignedIn, site: &Site, id: Uuid) -> Result<String> {
        let (mut attempt, act) = self.act(me, id).await?;
        let (question, asked) = self.passkeys.ask(site)?;
        attempt.challenge = Some(Challenge::SignIn(asked));
        attempt.act = Some(act);
        self.store.save_attempt(&attempt).await?;
        Ok(question)
    }

    /// Confirms an act with a passkey.
    pub async fn confirm_with_passkey(
        &self,
        me: &SignedIn,
        site: &Site,
        (id, answer): (Uuid, &str),
        client: &Client,
    ) -> Result<()> {
        let (attempt, act) = self.act(me, id).await?;
        let Some(Challenge::SignIn(asked)) = &attempt.challenge else {
            return Err(over());
        };
        let mut account = me.account.clone();
        let claimed = self.passkeys.claimed(answer);
        let credential = claimed.filter(|(whose, _)| *whose == account.data().id);
        let (_, credential) = credential.ok_or_else(unknown_passkey)?;
        let key = account.passkey(&credential).ok_or_else(unknown_passkey)?;
        let kept = self.passkeys.check(site, asked, answer, key)?;
        let kept = kept.ok_or_else(unknown_passkey)?;
        account.use_passkey(&credential, kept, (self.now)());
        self.confirmed(me, (attempt, act), &account, client).await
    }

    /// Confirms an act with a new code of the app. One for the drawer does not
    /// do: it leads to a new factor, not to power.
    pub async fn confirm_with_code(
        &self,
        me: &SignedIn,
        (id, code): (Uuid, &str),
        client: &Client,
    ) -> Result<()> {
        let (attempt, act) = self.act(me, id).await?;
        let (t, mut account) = (me.session.tenant, me.account.clone());
        let found = Found {
            account: account.clone(),
            knows_browser: false,
        };
        let guess = self.guess(t, "", Some(&found), &[], client, None);
        let tally = self.counted(&guess).await?;
        let used = match tally.verdict() {
            Verdict::Check => self.use_code(&mut account, code),
            _ => None,
        };
        if used != Some(Method::App) {
            self.was_wrong(tally, &me.account).await;
            self.refused(t, Some(me.session.account), client).await?;
            return Err(refusal(
                Kind::Unauthenticated,
                "this code is wrong or was used already",
            ));
        }
        self.store.take_back(&guess).await?;
        self.confirmed(me, (attempt, act), &account, client).await
    }

    async fn confirmed(
        &self,
        me: &SignedIn,
        (mut attempt, act): (Attempt, Act),
        account: &Account,
        client: &Client,
    ) -> Result<()> {
        // First what was used, which counts once; then what it is good for.
        let note = self.note(me, client, "act.confirm", "session", me.session.id);
        self.store.save(account, Ends::Nothing, &note).await?;
        attempt.act = Some(Act {
            proved: true,
            ..act
        });
        self.store.save_attempt(&attempt).await
    }
}

impl SignedIn {
    fn as_admin(&self, client: &Client) -> Admin {
        Admin {
            tenant: self.session.tenant,
            id: self.session.account,
            address: client.address.clone(),
            seen: None,
        }
    }
}
