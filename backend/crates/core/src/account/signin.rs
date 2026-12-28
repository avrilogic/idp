//! Signing in, step by step, and what a signed-in browser may do with itself.

use super::attempt::over;
use super::factor::{Typed, read_code};
use super::limits::Verdict;
use super::model::MAX_EMAIL;
use super::people::sign_in_first;
use super::typed::Place;
use super::{
    Account, Attempt, Challenge, Finish, First, Found, Guess, Method, News, PROOF_LENGTH,
    SESSION_LENGTH, Service, Session, Site, Strength, Tally,
};
use crate::kernel::{Actor, By, Error, Kind, Note, Origin, Result, TenantId, Time, Uuid, refusal};

/// Where a call comes from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Client {
    pub address: String,
    /// What counts as one place: the address, of IPv6 the first half.
    pub network: String,
    /// What the browser calls itself.
    pub browser: String,
}

/// A browser with a session, and the account it is signed in to.
#[derive(Clone, Debug, PartialEq)]
pub struct SignedIn {
    pub account: Account,
    pub session: Session,
}

/// How far a sign-in got with the password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entered {
    /// All the way; the token of the session.
    In(String),
    /// The password is right, but opens nothing alone. What the account has
    /// besides; a recovery code does, too.
    Missing { app: bool, passkey: bool },
}

impl Entered {
    pub(super) fn missing(a: &Account) -> Entered {
        Entered::Missing {
            app: a.data().app.is_some(),
            passkey: !a.data().passkeys.is_empty(),
        }
    }
}

/// What a browser had before it signed in.
#[derive(Default)]
pub(super) struct Before {
    /// The hash of its token, whatever that is worth.
    token: Option<Vec<u8>>,
    session: Option<Session>,
}

/// Somebody proved who they are.
struct Proof {
    /// With a code spent, or a passkey used.
    account: Account,
    /// Its version before that.
    checked: i64,
    methods: Vec<Method>,
    guess: Option<Guess>,
}

impl SignedIn {
    /// Whether the person showed lately that it is them, as well as their
    /// account can: only then they may change how they sign in. A recovery
    /// code is enough for that, or a lost phone could never be replaced, and
    /// so is the link from the machine.
    pub fn proved(&self, now: Time) -> bool {
        let needed = if self.account.protected() {
            Strength::Two
        } else {
            Strength::One
        };
        let good = self.session.strength() >= needed || self.has(Method::Emergency);
        good && now - self.session.signed_in_at <= PROOF_LENGTH
    }

    /// Refuses unless this is an administrator whose account is protected.
    /// Until then the right rests (T12).
    pub(super) fn check_right(&self) -> Result<()> {
        if !self.account.data().admin {
            return Err(refusal(Kind::Forbidden, "only administrators may do this"));
        }
        if !self.account.protected() {
            return Err(refusal(
                Kind::Precondition,
                "an administrator needs a passkey or an authenticator app; add one to your account first",
            ));
        }
        Ok(())
    }

    /// Whether the last sign-in is good enough for administration. A recovery
    /// code and the link from the machine are not: they lead to a new factor,
    /// not to power.
    pub(super) fn proved_for_right(&self, now: Time) -> bool {
        self.proved(now) && !self.has(Method::Recovery) && !self.has(Method::Emergency)
    }

    fn has(&self, method: Method) -> bool {
        self.session.methods.contains(&method)
    }

    pub fn actor(&self) -> Actor {
        Actor {
            tenant: self.session.tenant,
            id: self.session.account,
        }
    }

    pub fn origin(&self, client: &Client) -> Origin {
        Origin::person(self.session.account, &client.address)
    }
}

pub(super) fn wrong() -> Error {
    refusal(Kind::Unauthenticated, "e-mail or password is wrong")
}

fn wait() -> Error {
    refusal(
        Kind::Exhausted,
        "too many wrong passwords or codes; try again in a few minutes",
    )
}

pub(super) fn unknown_passkey() -> Error {
    refusal(
        Kind::Unauthenticated,
        "this passkey is not known here; it may have been removed",
    )
}

impl Service {
    /// Begins signing in for a browser. `browser` is the token that says
    /// which one it is; without one it gets a new one, returned beside the
    /// attempt.
    pub async fn begin(
        &self,
        t: TenantId,
        browser: Option<&str>,
    ) -> Result<(Attempt, Option<String>)> {
        let new = browser.is_none().then(|| self.secrets.new_token());
        let token = browser.or(new.as_deref()).unwrap_or_default();
        let hash = self.secrets.hash(token);
        let attempt = Attempt::new(t, (self.new_id)(), hash, (self.now)());
        self.store.begin_attempt(&attempt).await?;
        Ok((attempt, new))
    }

    /// The attempt, if it is this browser's and still open.
    pub(super) async fn attempt(
        &self,
        t: TenantId,
        (id, browser): (Uuid, &str),
    ) -> Result<Attempt> {
        let attempt = self.store.attempt(t, id).await?;
        let attempt = attempt.filter(|a| a.act.is_none()).ok_or_else(over)?;
        attempt.check(&self.secrets.hash(browser), (self.now)())?;
        Ok(attempt)
    }

    /// Checks address and password. A plain account is signed in then, a
    /// protected one needs a code or a passkey more. `replaces` is the token
    /// of the session this browser had.
    ///
    /// Unknown address, wrong password and a password that rests get the same
    /// answer after the same work (T10, T11 of the threat model).
    pub async fn try_password(
        &self,
        t: TenantId,
        who: (Uuid, &str),
        (email, password): (&str, &str),
        replaces: Option<&str>,
        client: &Client,
    ) -> Result<Entered> {
        let mut attempt = self.attempt(t, who).await?;
        let typed = email.trim().to_lowercase();
        if typed.len() > MAX_EMAIL {
            return Err(wrong()); // no account has it
        }
        let found = self.store.by_email(t, &typed, &attempt.browser).await?;
        let found = found.filter(|f| f.account.known_as(&typed));
        let guess = self.guess(t, &typed, found.as_ref(), &attempt.browser, client, None);
        let account = found.map(|f| f.account);
        let tally = self.counted(&guess).await?;
        if !self
            .right_password(&guess, tally, account.as_ref(), password)
            .await?
        {
            self.refused(t, guess.account, client).await?;
            return Err(wrong());
        }
        let account = account.ok_or_else(wrong)?;
        if let Err(closed) = account.check_open() {
            self.store.take_back(&guess).await?;
            return Err(closed);
        }
        if account.protected() {
            // It was no wrong one, but it does not set the count back either:
            // else whoever has the password could try codes without end.
            self.store.take_back(&guess).await?;
            attempt.first = Some(First {
                account: account.data().id,
                at: guess.at,
                link: None,
            });
            self.store.save_attempt(&attempt).await?;
            return Ok(Entered::missing(&account));
        }
        let proof = Proof {
            checked: account.data().version,
            account,
            methods: vec![Method::Password],
            guess: Some(guess),
        };
        let before = self.before(t, replaces).await?;
        let token = self.enter(&attempt, proof, before, client).await?;
        Ok(Entered::In(token))
    }

    /// Checks a code of the app or for the drawer, after the password. Who is
    /// signed in here and only confirms that it is them needs no password:
    /// the code is what somebody with their cookie does not have.
    pub async fn try_code(
        &self,
        t: TenantId,
        who: (Uuid, &str),
        code: &str,
        replaces: Option<&str>,
        client: &Client,
    ) -> Result<String> {
        let attempt = self.attempt(t, who).await?;
        let before = self.before(t, replaces).await?;
        let of_session = before.session.as_ref().map(|s| s.account);
        let id = attempt.first.map(|f| f.account).or(of_session);
        let id = id.ok_or_else(|| refusal(Kind::Precondition, "first the password, then the code"));
        let found = self.store.by_id_at(t, id?, &attempt.browser).await?;
        let found = found.ok_or_else(over)?;
        if attempt.first.is_some() && !attempt.first_counts(&found.account) {
            return Err(over());
        }
        found.account.check_open()?;

        let guess = self.guess(t, "", Some(&found), &attempt.browser, client, None);
        let tally = self.counted(&guess).await?;
        let mut account = found.account;
        let checked = account.data().version;
        let used = match tally.verdict() {
            Verdict::Check => self.use_code(&mut account, code),
            _ => None,
        };
        let Some(method) = used else {
            self.was_wrong(tally, &account).await;
            self.refused(t, Some(account.data().id), client).await?;
            return Err(refusal(
                Kind::Unauthenticated,
                "this code is wrong or was used already",
            ));
        };
        let mut methods = vec![method];
        if let Some(first) = attempt.first {
            let by_link = first.link.is_some();
            methods.insert(
                0,
                if by_link {
                    Method::Upstream
                } else {
                    Method::Password
                },
            );
        }
        let (to, left) = (account.reader(), account.data().recovery.len());
        let proof = Proof {
            account,
            checked,
            methods,
            guess: Some(guess),
        };
        let token = self.enter(&attempt, proof, before, client).await?;
        if method == Method::Recovery {
            self.post.tell(t, to, News::RecoveryCodeUsed(left)).await;
        }
        Ok(token)
    }

    pub(super) fn use_code(&self, account: &mut Account, typed: &str) -> Option<Method> {
        match read_code(typed) {
            Typed::App(code) => {
                let seed = &account.data().app.as_ref()?.seed;
                let step = self.codes.step(seed, &code, (self.now)())?;
                account.use_app(step).then_some(Method::App)
            }
            Typed::Recovery(code) => account
                .use_recovery(&self.secrets.hash(&code))
                .then_some(Method::Recovery),
        }
    }

    /// Asks the device for any passkey of this site. Nobody has to say first
    /// who they are.
    pub async fn ask_passkey(&self, t: TenantId, who: (Uuid, &str), site: &Site) -> Result<String> {
        let mut attempt = self.attempt(t, who).await?;
        let (question, asked) = self.passkeys.ask(site)?;
        attempt.challenge = Some(Challenge::SignIn(asked));
        self.store.save_attempt(&attempt).await?;
        Ok(question)
    }

    /// Signs in with a passkey. It works also while the password rests, and
    /// turns it on again.
    pub async fn try_passkey(
        &self,
        t: TenantId,
        who: (Uuid, &str),
        (site, answer): (&Site, &str),
        replaces: Option<&str>,
        client: &Client,
    ) -> Result<String> {
        let attempt = self.attempt(t, who).await?;
        let Some(Challenge::SignIn(asked)) = &attempt.challenge else {
            return Err(over());
        };
        let (id, credential) = self.passkeys.claimed(answer).ok_or_else(unknown_passkey)?;
        let account = self.store.by_id(t, id).await?;
        let key = account.as_ref().and_then(|a| a.passkey(&credential));
        let read = key.map(|key| self.passkeys.check(site, asked, answer, key));
        let (Some(mut account), Some(now_so)) = (account.clone(), read.transpose()?.flatten())
        else {
            let named = account.map(|a| a.data().id);
            self.refused(t, named, client).await?;
            return Err(unknown_passkey());
        };
        account.check_open()?;
        let checked = account.data().version;
        account.use_passkey(&credential, now_so, (self.now)());
        let proof = Proof {
            account,
            checked,
            methods: vec![Method::Passkey],
            guess: None,
        };
        let before = self.before(t, replaces).await?;
        self.enter(&attempt, proof, before, client).await
    }

    /// What this browser had before.
    pub(super) async fn before(&self, t: TenantId, token: Option<&str>) -> Result<Before> {
        let Some(token) = token.map(|token| self.secrets.hash(token)) else {
            return Ok(Before::default());
        };
        let found = self.store.by_token(t, &token).await?;
        let session = found.map(|(session, _)| session);
        Ok(Before {
            token: Some(token),
            session: session.filter(|s| s.alive((self.now)())),
        })
    }

    /// The same without a guess: nobody can try who another service says it is.
    pub(super) async fn enter_with(
        &self,
        attempt: &Attempt,
        account: Account,
        method: Method,
        before: Before,
        client: &Client,
    ) -> Result<String> {
        let proof = Proof {
            checked: account.data().version,
            account,
            methods: vec![method],
            guess: None,
        };
        self.enter(attempt, proof, before, client).await
    }

    /// Everything is proved: signs the browser in and returns the token of the
    /// session.
    async fn enter(
        &self,
        attempt: &Attempt,
        proof: Proof,
        before: Before,
        client: &Client,
    ) -> Result<String> {
        let t = attempt.tenant;
        let token = self.secrets.new_token();
        let now = (self.now)();
        // Who proves once more that it is them stays signed in to the programs:
        // the session goes on, under a new token.
        let same = before
            .session
            .filter(|s| s.account == proof.account.data().id);
        let action = match same {
            Some(_) => "session.renew",
            None => "session.start",
        };
        let me = SignedIn {
            session: Session {
                tenant: t,
                id: same.as_ref().map_or_else(self.new_id, |s| s.id),
                account: proof.account.data().id,
                token_hash: self.secrets.hash(&token),
                created_at: same.map_or(now, |s| s.created_at),
                used_at: now,
                expires_at: now + SESSION_LENGTH,
                signed_in_at: now,
                methods: proof.methods,
                browser: client.browser.clone(),
                address: client.address.clone(),
                only_for: None,
            },
            account: proof.account,
        };
        let finish = Finish {
            attempt: Some(attempt),
            browser: &attempt.browser,
            guess: proof.guess.as_ref(),
            account: &me.account,
            checked: proof.checked,
            session: &me.session,
            replaces: before.token,
        };
        let mut note = me
            .origin(client)
            .note(now, action, "session", me.session.id);
        let words: Vec<&str> = me.session.methods.iter().map(|m| m.word()).collect();
        note.after = Some(words.join(" "));
        let new = match self.store.finish(&finish, &note).await {
            Err(e) if e.kind() == Some(Kind::Conflict) => {
                // What was typed was right; the account or the attempt changed.
                if let Some(guess) = &proof.guess {
                    self.store.take_back(guess).await?;
                }
                return Err(over());
            }
            done => done?,
        };
        // Not for the first one of an account: there is nothing to compare.
        if new {
            let news = News::NewBrowser {
                at: now,
                browser: client.browser.clone(),
                address: client.address.clone(),
                linked: me.session.methods.contains(&Method::Upstream),
            };
            let to = me.account.reader();
            self.post.tell(t, to, news).await;
        }
        Ok(token)
    }

    /// Notes that somebody did not get in.
    pub(super) async fn refused(
        &self,
        t: TenantId,
        account: Option<Uuid>,
        client: &Client,
    ) -> Result<()> {
        let origin = Origin::new(By::Stranger, &client.address);
        let mut note = origin.note((self.now)(), "session.refuse", "account", Uuid::nil());
        note.object = account.map_or(String::new(), |id| format!("account:{id}"));
        self.store.note(t, &note).await
    }

    pub(super) fn guess(
        &self,
        t: TenantId,
        typed: &str,
        found: Option<&Found>,
        browser: &[u8],
        client: &Client,
        program: Option<Place<'_>>,
    ) -> Guess {
        let account = found.map(|f| f.account.data().id);
        let known = found.is_some_and(|f| f.knows_browser);
        // By what was typed, as for an address that nobody has: counted by the
        // account, "wait" would tell a stranger that two addresses are one
        // person (T10). A browser that the account knows is no stranger's.
        let whose = match account {
            Some(id) if known || typed.is_empty() => id.to_string(),
            _ => typed.to_owned(),
        };
        let place = if known {
            format!("browser {browser:?}")
        } else {
            client.network.clone()
        };
        // Each program for itself: one that lies about the network must not use
        // up the tries of the people there (T11, T19).
        let place = match program {
            Some(p) => format!("{place} client:{}", p.id),
            None => place,
        };
        Guess {
            tenant: t,
            id: (self.new_id)(),
            who: self.secrets.hash(&format!("{whose} {place}")),
            network: client.network.clone(),
            account,
            known_browser: known.then(|| browser.to_vec()),
            program: program.map(|p| p.id.to_owned()),
            at: (self.now)(),
        }
    }

    /// Counts a guess before it is looked at. What was right still counts
    /// until the caller finishes or takes it back.
    pub(super) async fn counted(&self, g: &Guess) -> Result<Tally> {
        let tally = self.store.count(g).await?;
        self.not_too_many(g, tally).await
    }

    pub(super) async fn not_too_many(&self, g: &Guess, tally: Tally) -> Result<Tally> {
        if tally.verdict() == Verdict::Wait {
            self.store.take_back(g).await?;
            return Err(wait());
        }
        Ok(tally)
    }

    pub(super) async fn was_wrong(&self, tally: Tally, account: &Account) {
        if tally.is_last() {
            let (t, to) = (account.data().tenant, account.reader());
            self.post.tell(t, to, News::PasswordRests).await;
        }
    }

    /// Whether the password is right, within the limits.
    pub(super) async fn right_password(
        &self,
        g: &Guess,
        tally: Tally,
        account: Option<&Account>,
        password: &str,
    ) -> Result<bool> {
        let hash = account
            .and_then(|a| a.data().password.as_ref())
            .filter(|_| tally.verdict() == Verdict::Check);
        let checked = self
            .secrets
            .verify_password(hash.unwrap_or(&self.decoy), password)
            .await;
        let right = match checked {
            Ok(right) => right && hash.is_some(),
            Err(e) => {
                self.store.take_back(g).await?;
                return Err(e);
            }
        };
        if let Some(account) = account.filter(|_| !right) {
            self.was_wrong(tally, account).await;
        }
        Ok(right)
    }

    /// Returns who a session token belongs to, and notes that it was used.
    pub async fn authenticate(
        &self,
        t: TenantId,
        token: &str,
        client: &Client,
    ) -> Result<SignedIn> {
        let mut me = self.recognise(t, token).await?;
        let (session, now) = (&mut me.session, (self.now)());
        if session.stale(now) {
            session.used_at = now;
            session.address.clone_from(&client.address);
            self.store.used(session).await?;
        }
        Ok(me)
    }

    /// The same for what a page asks by itself. A window that stands open is
    /// nobody who is there, and the session ends as if it were closed.
    pub async fn recognise(&self, t: TenantId, token: &str) -> Result<SignedIn> {
        let found = self.store.by_token(t, &self.secrets.hash(token)).await?;
        let (session, account) = found.ok_or_else(sign_in_first)?;
        if !session.alive((self.now)()) || account.check_open().is_err() {
            return Err(sign_in_first());
        }
        Ok(SignedIn { account, session })
    }

    /// A token for a browser that has none yet.
    pub fn new_browser(&self) -> String {
        self.secrets.new_token()
    }

    /// Ends a session, if it is still there.
    pub async fn end_session_of(
        &self,
        t: TenantId,
        account: Uuid,
        session: Uuid,
        origin: &Origin,
    ) -> Result<()> {
        let actor = Actor {
            tenant: t,
            id: account,
        };
        let note = origin.note((self.now)(), "session.end", "session", session);
        match self.store.end_session(actor, session, &note).await {
            Err(e) if e.kind() == Some(Kind::NotFound) => Ok(()),
            done => done,
        }
    }

    /// Ends the session of a token, if there is one.
    pub async fn sign_out(&self, t: TenantId, token: &str, client: &Client) -> Result<()> {
        let found = self.store.by_token(t, &self.secrets.hash(token)).await?;
        let Some((session, account)) = found else {
            return Ok(());
        };
        let me = SignedIn { account, session };
        let (id, origin) = (me.session.id, me.origin(client));
        self.end_session_of(t, me.session.account, id, &origin)
            .await
    }

    pub async fn sessions(&self, me: &SignedIn) -> Result<Vec<Session>> {
        self.store.sessions(me.actor(), (self.now)()).await
    }

    pub async fn end_session(&self, me: &SignedIn, id: Uuid, client: &Client) -> Result<()> {
        let note = self.note(me, client, "session.end", "session", id);
        self.store.end_session(me.actor(), id, &note).await
    }

    /// Ends every session of the account but this one.
    pub async fn end_others(&self, me: &SignedIn, client: &Client) -> Result<()> {
        let note = self.note(
            me,
            client,
            "session.end_others",
            "account",
            me.session.account,
        );
        self.store
            .end_others(me.actor(), me.session.id, &note)
            .await
    }

    pub(super) fn note(
        &self,
        me: &SignedIn,
        client: &Client,
        action: &'static str,
        kind: &str,
        id: Uuid,
    ) -> Note {
        me.origin(client).note((self.now)(), action, kind, id)
    }
}
