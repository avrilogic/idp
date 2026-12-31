use super::factor::{MAX_LINKS, MAX_PASSKEYS};
use super::{App, Link, Passkey, password};
use crate::kernel::{Duration, Error, Kind, Result, TenantId, Time, Uuid, refusal};

const MAX_NAME: usize = 80;
const USERNAME: std::ops::RangeInclusive<usize> = 2..=32;
pub(super) const MAX_EMAIL: usize = 254;
const MAX_ADDRESSES: usize = 5;
/// So long an address that was replaced still opens the way back.
pub const OLD_ADDRESS_LENGTH: Duration = Duration::days(7);
/// So long an account that somebody left can be brought back.
pub const LEAVING_LENGTH: Duration = Duration::days(30);
/// So long the owner has to stop a reset.
pub const RESET_DELAY: Duration = Duration::DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    /// An admin closed it: nobody signs in, everything else stays.
    Suspended,
    /// Somebody removed it. It is gone after `LEAVING_LENGTH`.
    Leaving,
}

/// What somebody needs besides a link sent by mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Mail,
    /// A recovery code or a code of the app, too.
    MailAndCode,
}

/// An e-mail address of an account. Only a confirmed one finds the account.
#[derive(Clone, Debug, PartialEq)]
pub struct Email {
    pub id: Uuid,
    pub email: String,
    pub confirmed_at: Option<Time>,
    pub primary: bool,
    /// The owner chose it for mails; without one it is the primary one.
    pub mailed: bool,
    /// The programs that know the owner by it. The others know the primary one.
    pub programs: Vec<String>,
    /// The owner removed it; until then it opens the way back and nothing else.
    pub recovery_until: Option<Time>,
}

/// Whom news about an account is for, and where they get it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reader {
    pub account: Uuid,
    /// The one address for whatever does not go to all of them.
    pub address: String,
    /// The confirmed addresses.
    pub own: Vec<(Uuid, String)>,
    /// Those that were removed and still open the way back.
    pub old: Vec<String>,
}

impl Reader {
    /// Every address that opens the account. Somebody may have taken over one
    /// mailbox; the others still warn the owner.
    pub fn everywhere(&self) -> Vec<String> {
        let own = self.own.iter().map(|(_, email)| email);
        own.chain(&self.old).cloned().collect()
    }

    /// The address that was chosen for something, if it is still there.
    pub fn at(&self, chosen: Option<Uuid>) -> &str {
        let mut own = self.own.iter();
        let found = own.find(|(id, _)| Some(*id) == chosen);
        found.map_or(&self.address, |(_, email)| email)
    }
}

/// What an account consists of.
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub tenant: TenantId,
    pub id: Uuid,
    /// Counts the changes. A store saves only what follows on what it has.
    pub version: i64,
    pub state: State,
    pub name: String,
    /// For software that knows people by such a name. Only admins set it.
    pub username: Option<String>,
    /// The language that its person reads (BCP 47), if they said so.
    pub language: Option<String>,
    /// The groups it is in.
    pub groups: Vec<Uuid>,
    pub emails: Vec<Email>,
    /// The hash of the password, if there is one.
    pub password: Option<String>,
    pub password_set_at: Option<Time>,
    /// Accounts elsewhere that open this one.
    pub links: Vec<Link>,
    pub passkeys: Vec<Passkey>,
    pub app: Option<App>,
    /// The hashes of the recovery codes that are left.
    pub recovery: Vec<Vec<u8>>,
    pub admin: bool,
    /// The password is not to be typed in programs.
    pub only_here: bool,
    pub created_at: Time,
    pub leaving_since: Option<Time>,
    /// When everything it signs in with is taken away, if the owner does not
    /// stop it.
    pub reset_at: Option<Time>,
    /// The address that stays then.
    pub reset_to: Option<Uuid>,
}

/// Which sessions end with a change. The store ends them in the same
/// transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    Nothing,
    All,
    /// And the keys of the account: somebody else may have made them.
    Everything,
    /// All but the session the change was made from.
    AllBut(Uuid),
}

/// What a new account is opened with.
#[derive(Clone, Debug, PartialEq)]
pub enum FirstKey {
    /// A password, by its hash.
    Password(String),
    Link(Link),
}

/// A person's account. It changes through its methods only.
#[derive(Clone, Debug, PartialEq)]
pub struct Account(Data);

impl Account {
    /// A new account. Whoever makes it vouches for the address: the command
    /// line, or a code that was sent there.
    pub(super) fn new(
        tenant: TenantId,
        (id, email_id): (Uuid, Uuid),
        email: &str,
        name: &str,
        admin: bool,
        key: FirstKey,
        now: Time,
    ) -> Result<Account> {
        let (password, link) = match key {
            FirstKey::Password(hash) => (Some(hash), None),
            FirstKey::Link(link) => (None, Some(link)),
        };
        Ok(Account(Data {
            tenant,
            id,
            version: 1,
            state: State::Active,
            name: clean_name(name)?,
            username: None,
            language: None,
            groups: vec![],
            emails: vec![Email {
                id: email_id,
                email: clean_email(email)?,
                confirmed_at: Some(now),
                primary: true,
                mailed: false,
                programs: vec![],
                recovery_until: None,
            }],
            password_set_at: password.is_some().then_some(now),
            password,
            links: link.into_iter().collect(),
            passkeys: vec![],
            app: None,
            recovery: vec![],
            admin,
            only_here: false,
            created_at: now,
            leaving_since: None,
            reset_at: None,
            reset_to: None,
        }))
    }

    /// For stores.
    pub fn restore(data: Data) -> Account {
        Account(data)
    }

    pub fn data(&self) -> &Data {
        &self.0
    }

    /// The address people know it by.
    pub fn email(&self) -> &str {
        let mut all = self.0.emails.iter();
        all.find(|e| e.primary).map_or("", |e| &e.email)
    }

    /// The one that a program knows.
    pub fn email_for(&self, program: &str) -> &str {
        let mut all = self.0.emails.iter();
        let chosen = all.find(|e| e.programs.iter().any(|p| p == program));
        chosen.map_or(self.email(), |e| &e.email)
    }

    /// Where its mails go.
    pub fn reader(&self) -> Reader {
        let all = self.0.emails.iter().filter(|e| e.confirmed_at.is_some());
        let (own, old): (Vec<_>, Vec<_>) = all.partition(|e| e.recovery_until.is_none());
        let chosen = own.iter().find(|e| e.mailed);
        Reader {
            account: self.0.id,
            address: chosen.map_or(self.email(), |e| &e.email).to_owned(),
            own: own.iter().map(|e| (e.id, e.email.clone())).collect(),
            old: old.iter().map(|e| e.email.clone()).collect(),
        }
    }

    /// Refuses unless the account may be used. Only somebody who has proved
    /// to be the owner may read the reason.
    pub fn check_open(&self) -> Result<()> {
        match self.0.state {
            State::Active => Ok(()),
            State::Suspended => Err(refusal(
                Kind::Precondition,
                "this account is suspended; ask an administrator",
            )),
            State::Leaving => Err(refusal(
                Kind::Precondition,
                "this account was removed; an administrator can still bring it back",
            )),
        }
    }

    pub fn suspend(&mut self) -> Result<Ends> {
        if self.0.state != State::Active {
            return Err(refusal(
                Kind::Precondition,
                "only an active account can be suspended",
            ));
        }
        self.0.state = State::Suspended;
        // Or letting somebody in again would give it, without a touch (FR-022).
        self.0.admin = false;
        self.0.version += 1;
        Ok(Ends::All)
    }

    pub fn resume(&mut self) -> Result<Ends> {
        if self.0.state != State::Suspended {
            return Err(refusal(Kind::Precondition, "this account is not suspended"));
        }
        self.0.state = State::Active;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Closes the account for good, but not at once.
    pub fn leave(&mut self, now: Time) -> Result<Ends> {
        if self.0.state == State::Leaving {
            return Err(refusal(
                Kind::Precondition,
                "this account is removed already",
            ));
        }
        self.0.state = State::Leaving;
        self.0.leaving_since = Some(now);
        self.0.admin = false;
        (self.0.reset_at, self.0.reset_to) = (None, None);
        self.0.version += 1;
        Ok(Ends::All)
    }

    pub fn bring_back(&mut self) -> Result<Ends> {
        if self.0.state != State::Leaving {
            return Err(refusal(Kind::Precondition, "this account is not removed"));
        }
        self.0.state = State::Active;
        self.0.leaving_since = None;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Whether the time to bring it back is over.
    pub(super) fn is_over(&self, now: Time) -> bool {
        let since = self.0.leaving_since;
        since.is_some_and(|since| now >= since + LEAVING_LENGTH)
    }

    /// The groups of an account that is not stored yet.
    pub(super) fn join_groups(&mut self, groups: Vec<Uuid>) {
        self.0.groups = groups;
    }

    /// Several steps that are saved together count as one change.
    pub(super) fn as_one_change(&mut self, before: i64) {
        self.0.version = before + 1;
    }

    /// Whether somebody may sign in with this address.
    pub(super) fn known_as(&self, email: &str) -> bool {
        let mut all = self.0.emails.iter();
        all.any(|e| e.email == email && e.confirmed_at.is_some() && e.recovery_until.is_none())
    }

    /// Whether this address opens the way back.
    pub(super) fn found_by(&self, email: &str, now: Time) -> bool {
        let old = |e: &Email| e.recovery_until.is_some_and(|until| now < until);
        let mut all = self.0.emails.iter();
        self.known_as(email) || all.any(|e| e.email == email && old(e))
    }

    /// Refuses an address that cannot be added.
    pub(super) fn check_new_address(&self, email: &str) -> Result<()> {
        self.check_open()?;
        if self.known_as(email) {
            return Err(refusal(Kind::Exists, "this address is yours already"));
        }
        if self.0.emails.len() >= MAX_ADDRESSES {
            return Err(refusal(
                Kind::Precondition,
                format!("an account has at most {MAX_ADDRESSES} addresses; remove one first"),
            ));
        }
        Ok(())
    }

    /// Adds an address that was confirmed just now.
    pub fn add_address(&mut self, id: Uuid, email: &str, now: Time) -> Result<Ends> {
        let email = clean_email(email)?;
        self.0
            .emails
            .retain(|e| e.email != email || e.recovery_until.is_none());
        self.check_new_address(&email)?;
        self.0.emails.push(Email {
            id,
            email,
            confirmed_at: Some(now),
            primary: false,
            mailed: false,
            programs: vec![],
            recovery_until: None,
        });
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    pub fn set_primary_address(&mut self, id: Uuid) -> Result<Ends> {
        self.check_open()?;
        let mut all = self.0.emails.iter();
        if !all.any(|e| e.id == id && e.recovery_until.is_none()) {
            return Err(no_address());
        }
        for e in &mut self.0.emails {
            e.primary = e.id == id;
            e.mailed &= !e.primary;
            if e.primary {
                e.programs.clear();
            }
        }
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Chooses the address that a program knows; None: the primary one, whichever
    /// that is. The primary one is no choice of its own here either.
    pub fn set_program_address(&mut self, program: &str, id: Option<Uuid>) -> Result<Ends> {
        self.check_open()?;
        let mut all = self.0.emails.iter();
        if id.is_some_and(|id| !all.any(|e| e.id == id && e.recovery_until.is_none())) {
            return Err(no_address());
        }
        for e in &mut self.0.emails {
            e.programs.retain(|p| p != program);
            if Some(e.id) == id && !e.primary {
                e.programs.push(program.to_owned());
            }
        }
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Chooses where mails go that do not go to every address. The primary one
    /// is no choice of its own: mails follow it then.
    pub fn set_mail_address(&mut self, id: Uuid) -> Result<Ends> {
        self.check_open()?;
        let mut all = self.0.emails.iter();
        if !all.any(|e| e.id == id && e.recovery_until.is_none()) {
            return Err(no_address());
        }
        for e in &mut self.0.emails {
            e.mailed = e.id == id && !e.primary;
        }
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Both at once, for the mails and for these programs.
    pub fn use_address_everywhere(&mut self, id: Uuid, programs: &[String]) -> Result<Ends> {
        let ends = self.set_mail_address(id)?;
        for e in &mut self.0.emails {
            e.programs.retain(|p| !programs.contains(p));
            if e.mailed {
                e.programs.extend_from_slice(programs);
            }
        }
        Ok(ends)
    }

    /// Takes an address away and returns it. If it is older than the primary
    /// one, it opens the way back for a while: somebody else may have replaced
    /// it. The address of a thief is always the younger one.
    pub fn remove_address(&mut self, id: Uuid, now: Time) -> Result<(Ends, String)> {
        self.check_open()?;
        let primary = self.0.emails.iter().find(|e| e.primary);
        let since = primary.and_then(|e| e.confirmed_at);
        let mut all = self.0.emails.iter();
        let at = all.position(|e| e.id == id && e.recovery_until.is_none());
        let at = at.ok_or_else(no_address)?;
        if self.0.reset_to == Some(id) {
            return Err(refusal(
                Kind::Precondition,
                "a planned reset leads to this address; stop it first",
            ));
        }
        let e = &mut self.0.emails[at];
        if e.primary {
            return Err(refusal(
                Kind::Precondition,
                "this is the primary address; make another one the primary first",
            ));
        }
        let email = e.email.clone();
        if e.confirmed_at < since {
            e.recovery_until = Some(now + OLD_ADDRESS_LENGTH);
            e.mailed = false;
            e.programs.clear();
        } else {
            self.0.emails.remove(at);
        }
        self.0.version += 1;
        Ok((Ends::Nothing, email))
    }

    /// What somebody who cannot sign in needs besides their mailbox; a refusal
    /// if that opens nothing here.
    pub(super) fn way_back(&self) -> Result<Way> {
        self.check_open()?;
        if self.0.admin {
            return Err(no_mail_opens());
        }
        Ok(match self.protected() {
            true => Way::MailAndCode,
            false => Way::Mail,
        })
    }

    /// Takes a new password from somebody who came back by an address. The
    /// address is the primary one now. Whoever locked the owner out may have
    /// added others and made links: links go, and so does every address that
    /// is younger than this one, or it would open the account again.
    pub(super) fn recover(&mut self, email: &str, hash: String, now: Time) -> Result<Ends> {
        self.way_back()?;
        let found = self.0.emails.iter().find(|e| e.email == email);
        let (id, since) = found
            .map(|e| (e.id, e.confirmed_at))
            .ok_or_else(no_address)?;
        self.0
            .emails
            .retain(|e| e.id == id || e.confirmed_at <= since);
        self.lead_to(id);
        self.0.links.clear();
        self.0.password = Some(hash);
        self.0.password_set_at = Some(now);
        (self.0.reset_at, self.0.reset_to) = (None, None);
        self.0.version += 1;
        Ok(Ends::Everything)
    }

    /// Mails go there as well, and programs know it: whoever locked the owner out
    /// may have chosen another address for them.
    fn lead_to(&mut self, id: Uuid) {
        for e in &mut self.0.emails {
            e.primary = e.id == id;
            e.mailed = false;
            e.programs.clear();
            if e.primary {
                e.recovery_until = None;
            }
        }
    }

    /// The address that somebody means, also one that only opens the way back.
    pub(super) fn address(&self, email: &str) -> Result<Uuid> {
        let mut all = self.0.emails.iter();
        let found = all.find(|e| e.email == email && e.confirmed_at.is_some());
        found.map(|e| e.id).ok_or_else(no_address)
    }

    /// Plans to take away what somebody signs in with, and every address but
    /// the one that is surely theirs. Returns when.
    pub fn plan_reset(&mut self, email: &str, now: Time) -> Result<Time> {
        self.check_open()?;
        if self.0.reset_at.is_some() {
            return Err(refusal(Kind::Precondition, "a reset is planned already"));
        }
        if self.way_back().is_ok_and(|way| way == Way::Mail) {
            return Err(refusal(
                Kind::Precondition,
                "a link by mail opens this account; there is nothing to reset",
            ));
        }
        let (at, to) = (now + RESET_DELAY, self.address(email)?);
        for e in self.0.emails.iter_mut().filter(|e| e.id == to) {
            // It must not run out meanwhile.
            e.recovery_until = e.recovery_until.map(|until| until.max(at + Duration::DAY));
        }
        (self.0.reset_at, self.0.reset_to) = (Some(at), Some(to));
        self.0.version += 1;
        Ok(at)
    }

    pub fn stop_reset(&mut self) -> Result<Ends> {
        if self.0.reset_at.take().is_none() {
            return Err(refusal(Kind::Precondition, "no reset is planned"));
        }
        self.0.reset_to = None;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Does the planned reset, if it is due. The right to administer goes, too:
    /// a way back leads to a new factor, not to power.
    pub(super) fn reset(&mut self, now: Time) -> Option<Ends> {
        self.0.reset_at.filter(|at| now >= *at)?;
        if let Some(to) = self.0.reset_to {
            self.keep_only(to);
        }
        self.clear_factors();
        self.0.admin = false;
        self.0.version += 1;
        Some(Ends::Everything)
    }

    /// Only a new password and this address are left, from the command line.
    pub fn start_over(&mut self, email: &str, hash: String, now: Time) -> Result<Ends> {
        self.check_open()?;
        self.keep_only(self.address(email)?);
        self.clear_factors();
        self.0.password = Some(hash);
        self.0.password_set_at = Some(now);
        self.0.version += 1;
        Ok(Ends::Everything)
    }

    /// A reset leaves an account that a mail opens: only to the right mailbox.
    fn keep_only(&mut self, id: Uuid) {
        self.0.emails.retain(|e| e.id == id);
        self.lead_to(id);
    }

    fn clear_factors(&mut self) {
        self.0.links.clear();
        self.0.passkeys.clear();
        self.0.recovery.clear();
        (self.0.app, self.0.reset_at, self.0.reset_to) = (None, None, None);
        (self.0.password, self.0.password_set_at) = (None, None);
    }

    /// Takes a username; an empty one takes it away.
    /// Takes another name to show.
    pub fn rename(&mut self, name: &str) -> Result<Ends> {
        self.check_open()?;
        self.0.name = clean_name(name)?;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    pub fn set_username(&mut self, name: &str) -> Result<Ends> {
        let name = name.trim().to_lowercase();
        let letters = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b);
        let ok = USERNAME.contains(&name.len())
            && name.bytes().all(letters)
            && name.starts_with(|c: char| c.is_ascii_lowercase());
        if !name.is_empty() && !ok {
            return Err(refusal(
                Kind::Invalid,
                format!(
                    "a username has {} to {} characters out of a-z, 0-9, - _ and ., and begins with a letter",
                    USERNAME.start(),
                    USERNAME.end()
                ),
            ));
        }
        self.0.username = Some(name).filter(|n| !n.is_empty());
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Takes the language that the person reads; an empty one takes it away.
    pub fn set_language(&mut self, tag: &str) -> Result<Ends> {
        self.check_open()?;
        if !tag.is_empty() && !is_language(tag) {
            let text = "this is no language that idp knows how to name";
            return Err(refusal(Kind::Invalid, text));
        }
        self.0.language = Some(tag.to_owned()).filter(|t| !t.is_empty());
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    pub fn set_groups(&mut self, mut groups: Vec<Uuid>) -> Ends {
        groups.sort();
        groups.dedup();
        self.0.groups = groups;
        self.0.version += 1;
        Ends::Nothing
    }

    /// Gives or takes the right to administer the tenant. It rests while the
    /// account is not protected (`SignedIn::check_right`).
    pub fn set_admin(&mut self, admin: bool) -> Result<Ends> {
        if self.0.admin == admin {
            let text = if admin {
                "they are an administrator already"
            } else {
                "they are no administrator"
            };
            return Err(refusal(Kind::Precondition, text));
        }
        if admin {
            self.check_open()?;
        }
        self.0.admin = admin;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Refuses a new password that is too easy for this account.
    pub(super) fn check_new_password(&self, new: &str) -> Result<()> {
        let mut about = vec![self.0.name.as_str()];
        about.extend(self.0.emails.iter().map(|e| e.email.as_str()));
        password::check(new, &about)
    }

    /// Takes a new password by its hash. Whoever else is signed in with this
    /// account may know the old one, so only `session` goes on.
    pub fn set_password(&mut self, hash: String, session: Uuid, now: Time) -> Result<Ends> {
        self.check_open()?;
        self.0.password = Some(hash);
        self.0.password_set_at = Some(now);
        self.0.version += 1;
        Ok(Ends::AllBut(session))
    }

    pub fn set_only_here(&mut self, only: bool) -> Result<Ends> {
        self.check_open()?;
        self.0.only_here = only;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Whether the password alone opens nothing. There is nothing between
    /// plain and protected: a passkey beside a password that still opens
    /// everything would protect nobody.
    pub fn protected(&self) -> bool {
        !self.0.passkeys.is_empty() || self.0.app.is_some()
    }

    pub fn remove_password(&mut self, session: Uuid) -> Result<Ends> {
        self.check_open()?;
        if self.0.password.is_none() {
            return Err(refusal(Kind::Precondition, "this account has no password"));
        }
        if self.0.passkeys.is_empty() && self.0.links.is_empty() {
            return Err(last_way());
        }
        self.0.password = None;
        self.0.password_set_at = None;
        self.0.version += 1;
        Ok(Ends::AllBut(session))
    }

    /// Whether there is something that a code can come after.
    fn has_first_step(&self) -> bool {
        self.0.password.is_some() || !self.0.links.is_empty()
    }

    pub(super) fn link(&self, upstream: Uuid, subject: &str) -> Option<&Link> {
        let mut all = self.0.links.iter();
        all.find(|l| l.upstream == upstream && l.subject == subject)
    }

    /// Lets an account elsewhere open this one.
    pub fn add_link(&mut self, new: Link) -> Result<Ends> {
        self.check_open()?;
        if self.link(new.upstream, &new.subject).is_some() {
            return Err(refusal(Kind::Exists, "this account is linked already"));
        }
        if self.0.links.len() >= MAX_LINKS {
            return Err(refusal(
                Kind::Precondition,
                format!("at most {MAX_LINKS} accounts can be linked; remove one first"),
            ));
        }
        self.0.links.push(new);
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Returns the link it was, too.
    pub fn remove_link(&mut self, id: Uuid, session: Uuid) -> Result<(Ends, Link)> {
        self.check_open()?;
        let mut all = self.0.links.iter();
        let at = all
            .position(|l| l.id == id)
            .ok_or_else(|| refusal(Kind::NotFound, "this link is gone already"))?;
        let others = self.0.password.is_some() || self.0.links.len() > 1;
        if !others && self.0.passkeys.is_empty() {
            return Err(last_way());
        }
        let link = self.0.links.remove(at);
        self.0.version += 1;
        Ok((Ends::AllBut(session), link))
    }

    pub fn passkey(&self, credential_id: &[u8]) -> Option<&Passkey> {
        let mut all = self.0.passkeys.iter();
        all.find(|p| p.credential_id == credential_id)
    }

    /// `codes` are the hashes of new recovery codes; the first passkey or app
    /// takes them.
    pub fn add_passkey(
        &mut self,
        mut new: Passkey,
        codes: Vec<Vec<u8>>,
        session: Uuid,
    ) -> Result<Ends> {
        self.check_open()?;
        if self.0.passkeys.len() >= MAX_PASSKEYS {
            return Err(refusal(
                Kind::Precondition,
                format!("an account has at most {MAX_PASSKEYS} passkeys; remove one first"),
            ));
        }
        new.name = clean_name(&new.name)?;
        let ends = self.protect(codes, session);
        self.0.passkeys.push(new);
        Ok(ends)
    }

    pub fn rename_passkey(&mut self, id: Uuid, name: &str) -> Result<Ends> {
        self.check_open()?;
        let name = clean_name(name)?;
        let mut all = self.0.passkeys.iter_mut();
        let key = all.find(|p| p.id == id).ok_or_else(no_passkey)?;
        key.name = name;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// Returns the name it had, too.
    pub fn remove_passkey(&mut self, id: Uuid, session: Uuid) -> Result<(Ends, String)> {
        self.check_open()?;
        let mut all = self.0.passkeys.iter();
        let at = all.position(|p| p.id == id).ok_or_else(no_passkey)?;
        if self.0.passkeys.len() == 1 && !self.has_first_step() {
            return Err(last_way());
        }
        let removed = self.0.passkeys.remove(at);
        Ok((self.factor_removed(session), removed.name))
    }

    /// Takes a new app; the one before counts no more. `codes` as with a
    /// passkey.
    pub fn set_app(&mut self, app: App, codes: Vec<Vec<u8>>, session: Uuid) -> Result<Ends> {
        self.check_open()?;
        if !self.has_first_step() {
            return Err(refusal(
                Kind::Precondition,
                "a code is asked after the password, and this account has none; set one first",
            ));
        }
        let ends = self.protect(codes, session);
        let before = self.0.app.replace(app);
        Ok(before.map_or(ends, |_| Ends::AllBut(session)))
    }

    pub fn remove_app(&mut self, session: Uuid) -> Result<Ends> {
        self.check_open()?;
        if self.0.app.take().is_none() {
            return Err(refusal(
                Kind::Precondition,
                "this account has no authenticator app",
            ));
        }
        Ok(self.factor_removed(session))
    }

    /// Takes new recovery codes by their hashes; those before count no more.
    pub fn set_recovery(&mut self, hashes: Vec<Vec<u8>>) -> Result<Ends> {
        self.check_open()?;
        if !self.protected() {
            return Err(refusal(
                Kind::Precondition,
                "recovery codes are for accounts with a passkey or an authenticator app",
            ));
        }
        self.0.recovery = hashes;
        self.0.version += 1;
        Ok(Ends::Nothing)
    }

    /// A passkey or an app comes. The first one brings the recovery codes, and
    /// ends the other sessions: somebody who is signed in with the password
    /// alone may be the reason for it.
    fn protect(&mut self, codes: Vec<Vec<u8>>, session: Uuid) -> Ends {
        self.0.version += 1;
        if self.protected() {
            return Ends::Nothing;
        }
        self.0.recovery = codes;
        Ends::AllBut(session)
    }

    fn factor_removed(&mut self, session: Uuid) -> Ends {
        if !self.protected() {
            self.0.recovery.clear();
        }
        self.0.version += 1;
        Ends::AllBut(session)
    }

    /// Whether a code of the app counts: each does once, and none that is
    /// older than the last one.
    pub(super) fn use_app(&mut self, step: i64) -> bool {
        let app = self.0.app.as_mut().filter(|a| a.last_step < step);
        let Some(app) = app else { return false };
        app.last_step = step;
        self.0.version += 1;
        true
    }

    /// Spends a recovery code.
    pub(super) fn use_recovery(&mut self, hash: &[u8]) -> bool {
        let before = self.0.recovery.len();
        self.0.recovery.retain(|h| h != hash);
        let spent = self.0.recovery.len() < before;
        self.0.version += i64::from(spent);
        spent
    }

    /// Notes the use of a passkey, and what the device counts.
    pub(super) fn use_passkey(&mut self, credential_id: &[u8], credential: String, now: Time) {
        let mut all = self.0.passkeys.iter_mut();
        if let Some(key) = all.find(|p| p.credential_id == credential_id) {
            key.credential = credential;
            key.used_at = Some(now);
            self.0.version += 1;
        }
    }
}

/// Why a mail does not open the account of somebody who administers something.
pub(super) fn no_mail_opens() -> Error {
    refusal(
        Kind::Forbidden,
        "the account of an administrator is not opened by mail; sign in with your password \
         and a recovery code, or ask another administrator",
    )
}

fn last_way() -> Error {
    refusal(
        Kind::Precondition,
        "this is the last way to sign in; add another one first",
    )
}

fn no_address() -> Error {
    refusal(Kind::NotFound, "this address is gone already")
}

fn no_passkey() -> Error {
    refusal(Kind::NotFound, "this passkey is gone already")
}

/// One rule for the edge and the command line: something before one @, a host
/// after it, nothing a mail header could trip over.
pub(super) fn clean_email(s: &str) -> Result<String> {
    let s = s.trim().to_lowercase();
    let ok = s.len() <= MAX_EMAIL
        && s.split_once('@').is_some_and(|(user, host)| {
            !user.is_empty()
                && !host.is_empty()
                && !host.contains('@')
                && !host.starts_with('.')
                && !host.ends_with('.')
        })
        && !s
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>()[],;:\\\"".contains(c));
    if !ok {
        return Err(refusal(Kind::Invalid, "enter a valid e-mail address"));
    }
    Ok(s)
}

pub(super) fn clean_name(s: &str) -> Result<String> {
    let s = s.trim();
    if !(1..=MAX_NAME).contains(&s.chars().count()) {
        return Err(refusal(
            Kind::Invalid,
            format!("name must have 1 to {MAX_NAME} characters"),
        ));
    }
    Ok(s.to_owned())
}

/// A tag such as `de`, `pt-BR` or `zh-Hant-TW`: programs get it as it is.
fn is_language(tag: &str) -> bool {
    let mut parts = tag.split('-').peekable();
    let lower = |s: &str| s.bytes().all(|b| b.is_ascii_lowercase());
    let first = |s: &str| (2..=3).contains(&s.len()) && lower(s);
    let script = |s: &str| s.len() == 4 && s.as_bytes()[0].is_ascii_uppercase() && lower(&s[1..]);
    let country = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase());
    let begins = tag.is_ascii() && parts.next().is_some_and(first);
    parts.next_if(|s| script(s));
    parts.next_if(|s| country(s));
    begins && parts.next().is_none()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn account() -> Account {
        Account::new(
            TenantId(Uuid::nil()),
            (Uuid::from_u128(1), Uuid::from_u128(2)),
            "Ada@Example.test",
            " Ada Lovelace ",
            false,
            FirstKey::Password("hash".into()),
            Time::UNIX_EPOCH,
        )
        .unwrap()
    }

    #[test]
    fn emails() {
        assert_eq!(clean_email(" A@Example.test ").unwrap(), "a@example.test");
        for bad in [
            "",
            "a",
            "@b",
            "a@",
            "a@b@c",
            "a b@c",
            "A <a@b.test>",
            "a@.b",
        ] {
            assert!(clean_email(bad).is_err(), "{bad:?}");
        }
    }

    /// Every action in every state: what comes out and which sessions end.
    #[test]
    fn every_action_in_every_state() {
        type Action = fn(&mut Account) -> Result<Ends>;
        /// What comes out from active, suspended and leaving; none is refused.
        type Outcomes = [Option<(State, Ends)>; 3];
        use State::{Active, Leaving, Suspended};
        const START: Time = Time::UNIX_EPOCH;
        const SESSION: Uuid = Uuid::from_u128(9);
        let (all, others) = (Ends::All, Ends::AllBut(SESSION));
        let same = |ends| [Some((Active, ends)), None, None];
        let actions: [(&str, Action, Outcomes); 21] = [
            (
                "open",
                |a| a.check_open().map(|()| Ends::Nothing),
                same(Ends::Nothing),
            ),
            (
                "suspend",
                Account::suspend,
                [Some((Suspended, all)), None, None],
            ),
            (
                "resume",
                Account::resume,
                [None, Some((Active, Ends::Nothing)), None],
            ),
            (
                "leave",
                |a| a.leave(START),
                [Some((Leaving, all)), Some((Leaving, all)), None],
            ),
            (
                "bring back",
                Account::bring_back,
                [None, None, Some((Active, Ends::Nothing))],
            ),
            (
                "set password",
                |a| a.set_password("new".into(), SESSION, START),
                same(others),
            ),
            (
                "add passkey",
                |a| a.add_passkey(passkey(1), vec![vec![1]], SESSION),
                same(others),
            ),
            (
                "set app",
                |a| a.set_app(app(), vec![vec![1]], SESSION),
                same(others),
            ),
            ("link", |a| a.add_link(link(2)), same(Ends::Nothing)),
            (
                "remove a link",
                |a| {
                    let removed = a.remove_link(Uuid::from_u128(1), SESSION);
                    removed.map(|(ends, _)| ends)
                },
                same(others),
            ),
            ("give the right", |a| a.set_admin(true), same(Ends::Nothing)),
            ("take the right", |a| a.set_admin(false), [None; 3]),
            ("rename", |a| a.rename(" Ada L. "), same(Ends::Nothing)),
            (
                "username",
                |a| a.set_username(" Ada "),
                [Active, Suspended, Leaving].map(|s| Some((s, Ends::Nothing))),
            ),
            (
                "add address",
                |a| a.add_address(SESSION, "b@x.test", START),
                same(Ends::Nothing),
            ),
            (
                "same primary",
                |a| a.set_primary_address(Uuid::from_u128(2)),
                same(Ends::Nothing),
            ),
            (
                "remove the primary address",
                |a| {
                    a.remove_address(Uuid::from_u128(2), START)
                        .map(|(ends, _)| ends)
                },
                [None; 3],
            ),
            (
                "recover",
                |a| a.recover("ada@example.test", "new".into(), START),
                same(Ends::Everything),
            ),
            (
                "plan a reset of what a mail opens",
                |a| {
                    a.plan_reset("ada@example.test", START)
                        .map(|_| Ends::Nothing)
                },
                [None; 3],
            ),
            ("stop a reset", Account::stop_reset, [None; 3]),
            (
                "start over",
                |a| a.start_over("ada@example.test", "new".into(), START),
                same(Ends::Everything),
            ),
        ];
        for (name, act, expected) in actions {
            for (from, expected) in [Active, Suspended, Leaving].into_iter().zip(expected) {
                let mut a = account();
                a.0.links = vec![link(1)];
                a.0.state = from;
                a.0.leaving_since = (from == Leaving).then_some(START);
                let before = a.clone();
                let ends = act(&mut a);
                let what = format!("{name} from {from:?}");
                let Some((state, e)) = expected else {
                    assert_eq!(ends.unwrap_err().kind(), Some(Kind::Precondition), "{what}");
                    assert_eq!(a, before, "{what} changes nothing");
                    continue;
                };
                assert_eq!((ends.unwrap(), a.0.state), (e, state), "{what}");
                assert_eq!(a.0.leaving_since.is_some(), state == Leaving, "{what}");
                let version = before.0.version + i64::from(a != before);
                assert_eq!(
                    a.0.version, version,
                    "{what}: a change has a version of its own"
                );
            }
        }
    }

    /// The younger address goes at once, the older one stays as a way back: a
    /// thief who replaces it does not lock the owner out, and does not keep a
    /// way back for themselves either.
    #[test]
    fn the_older_address_opens_the_way_back() {
        let (start, first, second) = (Time::UNIX_EPOCH, "ada@example.test", "new@example.test");
        let (one, two) = (Uuid::from_u128(2), Uuid::from_u128(3));
        let mut a = account();
        let later = start + Duration::HOUR;
        a.add_address(two, " New@Example.test ", later).unwrap();
        assert_eq!(
            a.add_address(two, second, later).unwrap_err().kind(),
            Some(Kind::Exists)
        );
        let owner = a.clone();
        a.remove_address(two, later).unwrap();
        assert!(!a.found_by(second, later), "gone at once");

        let mut a = owner;
        a.set_primary_address(two).unwrap();
        assert_eq!(a.email(), second);
        a.remove_address(one, later).unwrap();
        assert!(!a.known_as(first), "nobody signs in with it");
        assert_eq!(
            a.reader().everywhere(),
            [second, first],
            "it is told what happens"
        );
        assert!(a.set_primary_address(one).is_err());
        assert!(a.found_by(first, later + OLD_ADDRESS_LENGTH - Duration::SECOND));
        assert!(!a.found_by(first, later + OLD_ADDRESS_LENGTH));
        a.recover(first, "new".into(), later).unwrap();
        assert!(a.known_as(first), "whoever comes back with it has it again");
        assert_eq!(a.email(), first);
        assert_eq!(a.0.emails.len(), 1, "and the thief's is gone");
    }

    /// A thief with two addresses of their own: the older one of them opens the
    /// way back too, but not after the owner has come back.
    #[test]
    fn whoever_comes_back_is_alone() {
        let (start, owner) = (Time::UNIX_EPOCH, "ada@example.test");
        let ids = [3, 4].map(Uuid::from_u128);
        let mut a = account();
        for (n, id) in (1..).zip(ids) {
            let at = start + Duration::hours(n);
            a.add_address(id, &format!("t{n}@example.test"), at)
                .unwrap();
        }
        let now = start + Duration::hours(3);
        a.set_primary_address(ids[1]).unwrap();
        a.remove_address(ids[0], now).unwrap();
        a.remove_address(Uuid::from_u128(2), now).unwrap();
        assert!(a.found_by("t1@example.test", now), "older than the primary");
        let stolen = a.clone();

        let alone = |a: &Account| a.reader().everywhere() == [owner] && a.known_as(owner);
        a.recover(owner, "new".into(), now).unwrap();
        assert!(alone(&a));
        let mut a = stolen.clone();
        a.start_over(owner, "new".into(), now).unwrap();
        assert!(alone(&a));

        let mut a = stolen;
        a.add_passkey(passkey(1), vec![vec![1]], Uuid::nil())
            .unwrap();
        assert!(a.plan_reset("x@example.test", now).is_err());
        // On the last day of the owner's address.
        let now = now + OLD_ADDRESS_LENGTH - Duration::HOUR;
        let due = a.plan_reset(owner, now).unwrap();
        assert!(a.found_by(owner, due));
        a.reset(due).unwrap();
        assert!(alone(&a));
    }

    /// What a mail opens, by the kind of the account (T16).
    #[test]
    fn ways_back() {
        let session = Uuid::from_u128(9);
        let plain = account();
        let mut protected = account();
        protected
            .add_passkey(passkey(1), vec![vec![1]], session)
            .unwrap();
        let mut admin = protected.clone();
        admin.set_admin(true).unwrap();
        assert_eq!(plain.way_back().unwrap(), Way::Mail);
        assert_eq!(protected.way_back().unwrap(), Way::MailAndCode);
        assert_eq!(admin.way_back().unwrap_err().kind(), Some(Kind::Forbidden));
        assert!(
            admin
                .recover("ada@example.test", "new".into(), Time::UNIX_EPOCH)
                .is_err()
        );
    }

    #[test]
    fn a_reset_takes_a_day_and_the_right() {
        let (start, session) = (Time::UNIX_EPOCH, Uuid::from_u128(9));
        let mut a = account();
        a.add_passkey(passkey(1), vec![vec![1]], session).unwrap();
        a.set_admin(true).unwrap();
        let email = "ada@example.test";
        let due = a.plan_reset(email, start).unwrap();
        assert!(
            a.plan_reset(email, start).is_err(),
            "it does not begin anew"
        );
        assert!(a.remove_address(Uuid::from_u128(2), start).is_err());
        let mut stopped = a.clone();
        stopped.stop_reset().unwrap();
        assert_eq!(stopped.reset(due), None);
        assert_eq!(a.reset(due - Duration::SECOND), None);
        assert_eq!(a.reset(due), Some(Ends::Everything));
        assert!(!a.protected() && a.0.password.is_none() && !a.0.admin);
        assert_eq!(a.way_back().unwrap(), Way::Mail, "the rest is done by mail");
        assert_eq!(a.reset(due), None, "once");
    }

    #[test]
    fn who_left_can_come_back_for_a_while() {
        let start = Time::UNIX_EPOCH;
        let mut a = account();
        assert!(!a.is_over(start + LEAVING_LENGTH));
        a.leave(start).unwrap();
        assert!(!a.is_over(start + LEAVING_LENGTH - Duration::SECOND));
        assert!(a.is_over(start + LEAVING_LENGTH));
    }

    #[test]
    fn usernames() {
        let mut a = account();
        for (typed, kept) in [(" Ada.L ", Some("ada.l")), ("a-1", Some("a-1")), ("", None)] {
            a.set_username(typed).unwrap();
            assert_eq!(a.0.username.as_deref(), kept);
        }
        for bad in ["a", "1ada", "ada lovelace", "ada@x", "ädä", &"a".repeat(33)] {
            assert!(a.set_username(bad).is_err(), "{bad}");
        }
    }

    fn passkey(n: u8) -> Passkey {
        Passkey {
            id: Uuid::from_u128(n.into()),
            credential_id: vec![n],
            credential: "{}".into(),
            name: "Phone".into(),
            created_at: Time::UNIX_EPOCH,
            used_at: None,
        }
    }

    fn link(n: u8) -> Link {
        Link {
            id: Uuid::from_u128(n.into()),
            upstream: Uuid::nil(),
            subject: n.to_string(),
            shown: "ada@gmail.test".into(),
            created_at: Time::UNIX_EPOCH,
        }
    }

    /// A link stands for a password: what each can do without the other.
    #[test]
    fn a_link_is_a_way_to_sign_in() {
        let session = Uuid::from_u128(9);
        let one = Uuid::from_u128(1);
        let mut a = account();
        a.add_link(link(1)).unwrap();
        assert_eq!(a.add_link(link(1)).unwrap_err().kind(), Some(Kind::Exists));
        assert!(!a.protected(), "it is no second factor");
        a.remove_password(session).unwrap();
        assert!(a.clone().remove_link(one, session).is_err(), "the last way");
        assert_eq!(a.way_back().unwrap(), Way::Mail);
        a.set_app(app(), vec![vec![1]], session).unwrap();
        assert!(a.clone().remove_link(one, session).is_err(), "a code alone");
        a.add_passkey(passkey(1), vec![], session).unwrap();
        assert!(a.clone().remove_link(one, session).is_ok());

        let mut back = account();
        back.add_link(link(1)).unwrap();
        back.recover("ada@example.test", "new".into(), Time::UNIX_EPOCH)
            .unwrap();
        assert!(back.0.links.is_empty(), "whoever made it is out");
        for n in 1..=5 {
            back.add_link(link(n)).unwrap();
        }
        assert!(back.add_link(link(6)).is_err());
    }

    fn app() -> App {
        App {
            seed: vec![1],
            added_at: Time::UNIX_EPOCH,
            last_step: 5,
        }
    }

    /// All sets of factors: what can be removed, and what is left then.
    #[test]
    fn the_last_way_to_sign_in_stays() {
        let session = Uuid::from_u128(9);
        for (password, passkeys, has_app) in [
            (true, 0, false),
            (true, 0, true),
            (true, 1, false),
            (true, 1, true),
            (true, 2, false),
            (false, 1, false),
            (false, 2, false),
            (false, 1, true),
        ] {
            let mut a = account();
            a.0.password = password.then(|| "hash".into());
            a.0.passkeys = (0..passkeys).map(passkey).collect();
            a.0.app = has_app.then(app);
            a.0.recovery = vec![vec![1]];
            let set = format!("password {password}, passkeys {passkeys}, app {has_app}");
            assert_eq!(a.protected(), passkeys > 0 || has_app, "{set}");

            let mut b = a.clone();
            assert_eq!(b.remove_password(session).is_ok(), password && passkeys > 0);
            let mut b = a.clone();
            let gone = b.remove_passkey(Uuid::from_u128(0), session).is_ok();
            assert_eq!(gone, passkeys > 1 || (passkeys == 1 && password), "{set}");
            assert_eq!(b.0.recovery.is_empty(), gone && !b.protected(), "{set}");
            let mut b = a.clone();
            assert_eq!(b.remove_app(session).is_ok(), has_app, "{set}");
            assert_eq!(b.0.recovery.is_empty(), has_app && passkeys == 0, "{set}");
            assert_eq!(a.set_recovery(vec![]).is_ok(), a.protected(), "{set}");
        }
    }

    /// Only the first one brings codes; later ones leave those there are.
    #[test]
    fn the_first_one_protects() {
        let session = Uuid::from_u128(9);
        let mut a = account();
        let before = a.0.version;
        let first = a.add_passkey(passkey(1), vec![vec![1]], session);
        assert_eq!(first.unwrap(), Ends::AllBut(session));
        let second = a.add_passkey(passkey(2), vec![vec![2]], session);
        assert_eq!(second.unwrap(), Ends::Nothing);
        let app_too = a.set_app(app(), vec![vec![2]], session);
        assert_eq!(app_too.unwrap(), Ends::Nothing);
        let another = a.set_app(app(), vec![vec![2]], session);
        assert_eq!(
            another.unwrap(),
            Ends::AllBut(session),
            "the old phone is out"
        );
        assert_eq!(a.0.recovery, [vec![1]]);
        assert_eq!(a.0.version, before + 4, "each is one change");
        a.0.password = None;
        a.0.app = None;
        assert!(
            a.set_app(app(), vec![], session).is_err(),
            "without a password"
        );
    }

    #[test]
    fn a_code_counts_once() {
        let mut a = account();
        assert!(!a.use_app(6), "there is no app");
        a.0.app = Some(app());
        a.0.recovery = vec![vec![1], vec![2]];
        let before = a.0.version;
        assert!(!a.use_app(5));
        assert!(a.use_app(7) && !a.use_app(7) && !a.use_app(6));
        assert!(!a.use_recovery(&[3]));
        assert!(a.use_recovery(&[1]) && !a.use_recovery(&[1]));
        assert_eq!((a.0.recovery.len(), a.0.version), (1, before + 2));
    }

    /// News of every day has one address, whatever opens the account has all.
    #[test]
    fn one_address_gets_the_mails() {
        let (first, second) = ("ada@example.test", "new@example.test");
        let (one, two) = (Uuid::from_u128(2), Uuid::from_u128(3));
        let mut a = account();
        let later = Time::UNIX_EPOCH + Duration::HOUR;
        a.add_address(two, second, later).unwrap();
        assert_eq!(a.reader().address, first, "nobody chose one");
        a.set_mail_address(two).unwrap();
        let r = a.reader();
        assert_eq!((r.address.as_str(), a.email()), (second, first));
        assert_eq!(r.everywhere(), [first, second]);
        assert_eq!((r.at(Some(one)), r.at(None)), (first, second));
        assert_eq!(r.at(Some(Uuid::from_u128(9))), second, "that one is gone");
        assert!(a.set_mail_address(Uuid::from_u128(9)).is_err());

        let mut gone = a.clone();
        gone.remove_address(two, later).unwrap();
        assert_eq!(gone.reader().address, first, "back to the primary one");

        // The primary one is no choice: mails go along with it.
        a.set_primary_address(two).unwrap();
        a.set_primary_address(one).unwrap();
        assert_eq!(a.reader().address, first);
        a.set_mail_address(two).unwrap();
        a.set_mail_address(one).unwrap();
        a.set_primary_address(two).unwrap();
        assert_eq!(a.reader().address, second);

        // A removed one gets nothing but what every address gets, and a choice
        // does not outlive the one who locked the owner out.
        a.remove_address(one, later).unwrap();
        assert!(a.set_mail_address(one).is_err());
        assert_eq!(a.reader().at(Some(one)), second);
        a.recover(first, "new".into(), later).unwrap();
        assert_eq!(a.reader().address, first);
    }

    /// A program may know another address, and nobody else sees a difference.
    #[test]
    fn a_program_knows_the_chosen_address() {
        let (first, second) = ("ada@example.test", "new@example.test");
        let (one, two) = (Uuid::from_u128(2), Uuid::from_u128(3));
        let mut a = account();
        let later = Time::UNIX_EPOCH + Duration::HOUR;
        a.add_address(two, second, later).unwrap();
        a.set_program_address("notes", Some(two)).unwrap();
        let known = |a: &Account| {
            (
                a.email_for("notes").to_owned(),
                a.email_for("wiki").to_owned(),
            )
        };
        assert_eq!(known(&a), (second.into(), first.into()));
        assert_eq!((a.email(), &*a.reader().address), (first, first));
        let other = Some(Uuid::from_u128(9));
        assert!(a.set_program_address("notes", other).is_err());
        assert_eq!(known(&a).0, second, "a refusal changes nothing");

        // The primary one is no choice of its own: the program goes along.
        let mut back = a.clone();
        back.set_program_address("notes", None).unwrap();
        assert_eq!(known(&back).0, first);
        back.set_program_address("notes", Some(one)).unwrap();
        back.set_primary_address(two).unwrap();
        assert_eq!(known(&back), (second.into(), second.into()));
        a.set_primary_address(two).unwrap();
        a.set_primary_address(one).unwrap();
        assert_eq!(known(&a).0, first);

        // One for everything: what the primary one is told needs no choice, and
        // another program keeps its own.
        let all = ["notes".to_owned(), "wiki".to_owned()];
        a.set_program_address("shop", Some(two)).unwrap();
        let before = a.data().version;
        a.use_address_everywhere(two, &all).unwrap();
        assert_eq!(known(&a), (second.into(), second.into()));
        assert_eq!((a.reader().address.as_str(), a.email()), (second, first));
        assert_eq!(a.data().version, before + 1, "one change");
        assert!(a.use_address_everywhere(Uuid::from_u128(9), &all).is_err());
        a.use_address_everywhere(one, &all).unwrap();
        assert_eq!(known(&a), (first.into(), first.into()));
        assert_eq!(
            (a.reader().address.as_str(), a.email_for("shop")),
            (first, second)
        );

        // It does not outlive its address, nor whoever locked the owner out (T67).
        a.set_program_address("notes", Some(two)).unwrap();
        let mut gone = a.clone();
        gone.remove_address(two, later).unwrap();
        assert_eq!(known(&gone).0, first);
        assert!(gone.set_program_address("notes", Some(two)).is_err());
        a.recover(first, "new".into(), later).unwrap();
        assert_eq!(known(&a).0, first);
    }

    #[test]
    fn languages() {
        let mut a = account();
        for tag in ["de", "pt-BR", "zh-Hant-TW", "gsw"] {
            a.set_language(tag).unwrap();
            assert_eq!(a.data().language.as_deref(), Some(tag));
        }
        for bad in [
            "d",
            "DE",
            "de_DE",
            "de-de",
            "german",
            "de-",
            "-DE",
            "de-DE-x",
            "d\u{e9}",
            "de-H\u{e9}nt",
        ] {
            assert!(a.set_language(bad).is_err(), "{bad}");
        }
        a.set_language("").unwrap();
        assert_eq!(a.data().language, None);
    }

    #[test]
    fn mails_go_to_confirmed_addresses_only() {
        let mut a = account();
        a.0.emails.push(Email {
            id: Uuid::from_u128(3),
            email: "typed@example.test".into(),
            confirmed_at: None,
            primary: false,
            mailed: false,
            programs: vec![],
            recovery_until: None,
        });
        assert_eq!(a.reader().everywhere(), ["ada@example.test"]);
        assert_eq!(a.email(), "ada@example.test");
    }
}
