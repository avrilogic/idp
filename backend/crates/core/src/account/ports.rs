use super::{
    Account, Asked, Attempt, Ends, Group, Guess, Invitation, Listed, Mailed, Passkey, Reader,
    Session, Tally,
};
use crate::kernel::{Actor, Note, Result, TenantId, Time, Uuid, async_trait};

/// An account somebody named at the sign-in.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub account: Account,
    /// Whether this browser was signed in to it before.
    pub knows_browser: bool,
}

/// What a complete sign-in changes.
#[derive(Debug)]
pub struct Finish<'a> {
    /// None if it was typed in a program.
    pub attempt: Option<&'a Attempt>,
    /// Which browser it is, as a hash. Of one in a program nobody knows that:
    /// there it is the network.
    pub browser: &'a [u8],
    /// The last guess, if something was typed that can be guessed.
    pub guess: Option<&'a Guess>,
    /// The account with what the sign-in changed: a code is spent, a passkey
    /// was used.
    pub account: &'a Account,
    /// The version it had when it was checked; if it changed since, nothing
    /// happens.
    pub checked: i64,
    pub session: &'a Session,
    /// The session this browser had until now, if any. It ends, unless
    /// `session` goes on with its id.
    pub replaces: Option<Vec<u8>>,
}

/// Keeps accounts, attempts, limits and sessions. Every method is one
/// transaction, and a change writes its note in it. What belongs to another
/// tenant is not there.
#[async_trait]
pub trait Store: Send + Sync {
    /// Adds an account; `Kind::Exists` if its address or its link is taken. An
    /// invitation for the address is used up by it.
    async fn insert(&self, a: &Account, note: &Note) -> Result<()>;
    /// Finds an account by a confirmed address.
    async fn by_email(&self, t: TenantId, email: &str, browser: &[u8]) -> Result<Option<Found>>;
    /// Finds an account by what it is linked to.
    async fn by_upstream(
        &self,
        t: TenantId,
        upstream: Uuid,
        subject: &str,
    ) -> Result<Option<Account>>;
    async fn by_id(&self, t: TenantId, id: Uuid) -> Result<Option<Account>>;
    /// The same with what the account knows about this browser.
    async fn by_id_at(&self, t: TenantId, id: Uuid, browser: &[u8]) -> Result<Option<Found>>;
    /// Id and name of the programs that somebody uses and that follow when their
    /// address changes: they know them by their number, and hear of it.
    async fn that_follow_addresses(&self, who: Actor) -> Result<Vec<(String, String)>>;
    /// Saves an account and ends sessions; `Kind::Conflict` if somebody was
    /// faster.
    async fn save(&self, a: &Account, ends: Ends, note: &Note) -> Result<()>;
    /// The people whose name, username or address contains `search`, by name; at
    /// most `limit`.
    async fn people(&self, t: TenantId, search: &str, limit: i64) -> Result<Vec<Listed>>;
    /// The groups by name, each with how many are in it.
    async fn groups(&self, t: TenantId) -> Result<Vec<(Group, i64)>>;
    /// Adds a group or renames it; `Kind::Exists` if the name is taken.
    async fn save_group(&self, t: TenantId, g: &Group, note: &Note) -> Result<()>;
    /// Removes a group and everybody from it.
    async fn remove_group(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()>;
    /// Accounts for which something is planned: a reset, or the end.
    async fn with_a_date(&self, t: TenantId) -> Result<Vec<Uuid>>;
    /// Everybody who may administer and is not suspended.
    async fn admins(&self, t: TenantId) -> Result<Vec<Uuid>>;
    /// The photo of an account, if it has one.
    async fn photo(&self, t: TenantId, account: Uuid) -> Result<Option<Vec<u8>>>;
    /// Keeps another photo of the actor, or none.
    async fn save_photo(&self, actor: Actor, data: Option<&[u8]>, note: &Note) -> Result<()>;
    /// Removes an account that left, with all that is its own.
    async fn remove(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()>;

    /// Adds an invitation; an older one for the address goes. `Kind::Exists`
    /// if the address belongs to an account.
    async fn add_invitation(&self, i: &Invitation, note: &Note) -> Result<()>;
    /// The newest first.
    async fn invitations(&self, t: TenantId) -> Result<Vec<Invitation>>;
    async fn remove_invitation(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()>;

    /// Keeps what is sent by mail and returns how many there were lately with
    /// it. Those of one network or to one address are counted one after the
    /// other.
    async fn add_mailed(&self, m: &Mailed) -> Result<Asked>;
    async fn mailed(&self, t: TenantId, id: Uuid) -> Result<Option<Mailed>>;
    /// Finds what was sent by the hash of its link.
    async fn link(&self, t: TenantId, hash: &[u8]) -> Result<Option<Mailed>>;
    /// Counts a try of a code and returns how many there were with it.
    async fn count_try(&self, t: TenantId, id: Uuid) -> Result<Option<i32>>;
    /// The try was right and counts no more.
    async fn take_back_try(&self, t: TenantId, id: Uuid) -> Result<()>;
    /// Removes it. Of two calls, one gets `true`.
    async fn drop_mailed(&self, t: TenantId, id: Uuid) -> Result<bool>;

    /// Lets the password count again.
    async fn unlock_password(&self, t: TenantId, account: Uuid, note: &Note) -> Result<()>;

    async fn begin_attempt(&self, a: &Attempt) -> Result<()>;
    async fn attempt(&self, t: TenantId, id: Uuid) -> Result<Option<Attempt>>;
    /// Saves what the attempt has reached; `Kind::Conflict` if it is gone.
    async fn save_attempt(&self, a: &Attempt) -> Result<()>;
    /// Removes an attempt and returns it. Of two calls, one gets it.
    async fn take_attempt(&self, t: TenantId, id: Uuid) -> Result<Option<Attempt>>;

    /// Counts a guess as a wrong one and returns the counts with it. Guesses
    /// of one network or at one account are counted one after the other.
    async fn count(&self, g: &Guess) -> Result<Tally>;
    /// It was no wrong guess after all, or was not looked at.
    async fn take_back(&self, g: &Guess) -> Result<()>;
    /// Notes a refused sign-in.
    async fn note(&self, t: TenantId, note: &Note) -> Result<()>;

    /// Ends the attempt, starts the session, remembers the browser and sets
    /// the counts back. `Kind::Conflict` if the attempt is gone or the account
    /// changed, e.g. was suspended meanwhile. True if the account knows other
    /// browsers, but has not seen this one.
    async fn finish(&self, f: &Finish<'_>, note: &Note) -> Result<bool>;
    async fn by_token(&self, t: TenantId, token_hash: &[u8]) -> Result<Option<(Session, Account)>>;
    async fn used(&self, s: &Session) -> Result<()>;
    /// The sessions of the actor, the last used first.
    async fn sessions(&self, actor: Actor, now: Time) -> Result<Vec<Session>>;
    /// Ends one session of the actor; `Kind::NotFound` if there is none.
    async fn end_session(&self, actor: Actor, id: Uuid, note: &Note) -> Result<()>;
    /// Ends every session of the actor but `keep`.
    async fn end_others(&self, actor: Actor, keep: Uuid, note: &Note) -> Result<()>;

    /// Ends every session and every attempt of the tenant.
    async fn end_everything(&self, t: TenantId, note: &Note) -> Result<()>;

    /// Drops attempts, counts and sessions that are over.
    async fn tidy(&self, t: TenantId, now: Time) -> Result<()>;
}

/// Makes and checks what must not be guessable. It is a port because it
/// needs randomness and a slow hash that must not block the server.
#[async_trait]
pub trait Secrets: Send + Sync {
    /// `Kind::Exhausted` if too many are waiting already.
    async fn hash_password(&self, password: &str) -> Result<String>;
    async fn verify_password(&self, hash: &str, password: &str) -> Result<bool>;
    /// The same with a hash that somebody else made, if it is one of the kinds
    /// that programs have and not too much work.
    async fn fits_foreign(&self, hash: &str, password: &str) -> Result<bool>;
    /// Returns a first password to hand over.
    fn new_password(&self) -> String;
    /// Returns a random token; `hash` is what the store keeps of it.
    fn new_token(&self) -> String;
    /// Returns a code for the drawer: 80 random bits as 16 of the characters
    /// 0-9 and a-z without i, l, o and u.
    fn new_recovery_code(&self) -> String;
    /// Returns eight random digits.
    fn new_mail_code(&self) -> String;
    fn hash(&self, text: &str) -> Vec<u8>;
}

/// Whom people sign in to, as a browser sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub tenant: TenantId,
    pub name: String,
    /// Scheme, host and port, e.g. `https://id.example.org`. A passkey answers
    /// this address and no other.
    pub origin: String,
    /// Whether anybody may open an account.
    pub open_sign_up: bool,
}

/// Asks passkeys and checks their answers. Questions and answers are JSON, as
/// the browser takes and gives it; what comes back as a second text is for
/// the check and stays here.
pub trait Passkeys: Send + Sync {
    fn ask_new(&self, site: &Site, account: &Account) -> Result<(String, String)>;
    /// Returns the device's name for the new passkey and what to keep of it.
    /// None if the answer is not right.
    fn read_new(&self, site: &Site, asked: &str, answer: &str)
    -> Result<Option<(Vec<u8>, String)>>;
    /// Asks for any passkey of this site.
    fn ask(&self, site: &Site) -> Result<(String, String)>;
    /// Whose passkey an answer claims to be, and which one.
    fn claimed(&self, answer: &str) -> Option<(Uuid, Vec<u8>)>;
    /// Checks the answer; returns what to keep of the passkey now.
    fn check(
        &self,
        site: &Site,
        asked: &str,
        answer: &str,
        key: &Passkey,
    ) -> Result<Option<String>>;
}

/// Whom another service vouches for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vouched {
    pub upstream: Uuid,
    /// Who it is there.
    pub subject: String,
    /// What to call this account there: its address.
    pub shown: String,
    pub name: String,
    /// An address that service speaks for: whoever it vouches for reads its
    /// mails.
    pub email: Option<String>,
}

/// Other services that people can sign in with, e.g. Google.
#[async_trait]
pub trait Upstreams: Send + Sync {
    /// Id and name of each.
    async fn all(&self, t: TenantId) -> Result<Vec<(Uuid, String)>>;
    /// Where to send the browser, and what the answer is checked against; that
    /// stays here. The browser comes back with `attempt`.
    async fn ask(&self, site: &Site, upstream: Uuid, attempt: Uuid) -> Result<(String, String)>;
    /// Reads the code that the browser came back with.
    async fn read(&self, site: &Site, asked: &str, code: &str) -> Result<Vouched>;
}

/// What somebody does in programs, as far as it asks for more care here.
#[async_trait]
pub trait Duties: Send + Sync {
    /// Whether they administer something in one.
    async fn administrative(&self, t: TenantId, account: Uuid) -> Result<bool>;
}

/// A seed for an authenticator app.
#[derive(Clone, Debug, PartialEq)]
pub struct NewApp {
    /// To type into the app.
    pub secret: String,
    /// The same as an address, for a picture that the phone reads.
    pub address: String,
}

/// The codes of authenticator apps (RFC 6238).
pub trait Codes: Send + Sync {
    fn new_app(&self, site: &Site, email: &str) -> Result<NewApp>;
    /// The seed that `new_app` wrote as `secret`.
    fn seed(&self, secret: &str) -> Option<Vec<u8>>;
    /// Which time step a code belongs to, if it is right about now.
    fn step(&self, seed: &[u8], code: &str, now: Time) -> Option<i64>;
}

/// What people learn about their account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// Too many wrong passwords or codes: they count no more.
    PasswordRests,
    PasswordChanged,
    /// The same, typed in this program.
    PasswordChangedIn(String),
    /// This program has handed their account over, or takes it back.
    MovedIn(String),
    MovesOut(String),
    /// Something works in their place by a key of this name, or may do more.
    KeyMade(String),
    KeyWidened(String),
    /// It has a new secret.
    KeyRenewed(String),
    /// The same for an app, and the host that it comes from.
    AppConnected(String, String),
    /// An agent asks for something that its key may not do.
    KeyWishes(String),
    /// The secret of an app came back a second time, so its connection ended.
    AppCutOff(String),
    PasswordRemoved,
    PasskeyAdded(String),
    PasskeyRemoved(String),
    AppAdded,
    AppRemoved,
    RecoveryCodesNew,
    /// Somebody signed in with a browser that the account has not seen yet.
    NewBrowser {
        at: Time,
        /// What the browser calls itself (User-Agent).
        browser: String,
        address: String,
        /// Whether an account elsewhere vouched for them, e.g. Google.
        linked: bool,
    },
    /// The password was typed in a program, from a network that the account has
    /// not seen before.
    NewPlace {
        program: String,
        at: Time,
        browser: String,
        address: String,
    },
    /// An account elsewhere opens this one from now on, or no more.
    Linked(String),
    Unlinked(String),
    /// Somebody signed in with one; so many are left.
    RecoveryCodeUsed(usize),
    /// They may administer the tenant from now on, or no more.
    AdminRight(bool),
    AddressAdded(String),
    AddressRemoved(String),
    PrimaryAddress(String),
    /// Mails that do not go to every address go to this one from now on.
    MailAddress(String),
    /// The program with this name knows them by this address from now on.
    ProgramAddress(String, String),
    /// Both at once: these programs, and the address.
    AddressEverywhere(Vec<String>, String),
    /// Somebody set a new password with a link by mail.
    CameBack,
    /// Then, everything they sign in with is taken away.
    ResetPlanned(Time),
    ResetStopped,
    Reset,
    /// The account was removed.
    Leaving,
    /// The operator answers their report with this number. The cursor is one of
    /// its own for each answer.
    Answer {
        number: i32,
        text: String,
        cursor: i64,
    },
    /// To every administrator.
    OnMachine(OnMachine),
    /// To every administrator: too many wrong passwords came through this
    /// program; for a while nobody can type one there.
    TypingPauses(String),
    /// To every administrator: the backups stopped, and since when.
    Late(Late, Option<Time>),
    /// To every administrator: this one of two instances writes now, and
    /// whether somebody wanted it so.
    Writes {
        writer: u8,
        by_person: bool,
        term: i64,
    },
    /// To every administrator: it goes on without the other one.
    Alone {
        writer: u8,
        since: Time,
    },
}

impl News {
    /// Whether every address is told, and not only the one that was chosen for
    /// mails: the account opens in another way from now on, or was opened by
    /// somebody who has one of the mailboxes. Then this mailbox may be the one
    /// in the wrong hands (T15).
    pub fn is_for_every_address(&self) -> bool {
        match self {
            News::PasswordRests
            | News::PasswordChanged
            | News::PasswordChangedIn(_)
            | News::MovedIn(_)
            | News::MovesOut(_)
            | News::PasswordRemoved
            | News::PasskeyAdded(_)
            | News::PasskeyRemoved(_)
            | News::AppAdded
            | News::AppRemoved
            | News::RecoveryCodesNew
            | News::RecoveryCodeUsed(_)
            | News::Linked(_)
            | News::Unlinked(_)
            | News::AdminRight(_)
            | News::AddressAdded(_)
            | News::AddressRemoved(_)
            | News::PrimaryAddress(_)
            | News::MailAddress(_)
            | News::ProgramAddress(..)
            | News::AddressEverywhere(..)
            | News::CameBack
            | News::ResetPlanned(_)
            | News::ResetStopped
            | News::Reset
            | News::Leaving => true,
            News::NewBrowser { linked, .. } => *linked,
            News::NewPlace { .. }
            | News::KeyMade(_)
            | News::KeyWidened(_)
            | News::KeyRenewed(_)
            | News::AppConnected(..)
            | News::KeyWishes(_)
            | News::AppCutOff(_)
            | News::Answer { .. }
            | News::OnMachine(_)
            | News::TypingPauses(_)
            | News::Late(..)
            | News::Writes { .. }
            | News::Alone { .. } => false,
        }
    }

    /// Whether its mail may wait a few minutes for what else is changed, so that
    /// one mail tells it all. How somebody got in, and what they lose, never
    /// waits (T15).
    pub fn may_wait(&self) -> bool {
        match self {
            News::PasswordChanged
            | News::PasswordChangedIn(_)
            | News::PasswordRemoved
            | News::PasskeyAdded(_)
            | News::PasskeyRemoved(_)
            | News::AppAdded
            | News::AppRemoved
            | News::RecoveryCodesNew
            | News::Linked(_)
            | News::Unlinked(_)
            | News::MovedIn(_)
            | News::AdminRight(_)
            | News::AddressAdded(_)
            | News::AddressRemoved(_)
            | News::PrimaryAddress(_)
            | News::MailAddress(_)
            | News::ProgramAddress(..)
            | News::AddressEverywhere(..)
            | News::KeyMade(_)
            | News::KeyWidened(_)
            | News::KeyRenewed(_)
            | News::AppConnected(..) => true,
            News::NewBrowser { .. }
            | News::NewPlace { .. }
            | News::PasswordRests
            | News::RecoveryCodeUsed(_)
            | News::MovesOut(_)
            | News::CameBack
            | News::ResetPlanned(_)
            | News::ResetStopped
            | News::Reset
            | News::Leaving
            | News::KeyWishes(_)
            | News::AppCutOff(_)
            | News::Answer { .. }
            | News::OnMachine(_)
            | News::TypingPauses(_)
            | News::Late(..)
            | News::Writes { .. }
            | News::Alone { .. } => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Late {
    Backup,
    Journal,
    /// The disk is nearly full.
    Disk,
    /// The second instance has no copy.
    Copy,
    /// The witness does not answer.
    Witness,
    /// Somebody with another key wanted to be the other instance.
    Stranger,
}

/// What somebody did who has the machine itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnMachine {
    /// Made a link that signs an administrator in.
    Link,
    /// Signed everybody out.
    SignedOut,
    /// Replaced the signing keys at once.
    SigningKeys,
    /// Changed the sealing key.
    SealingKey,
    /// Restored a backup and opened sign-in again.
    Restored,
}

/// A mail that somebody waits for, because it goes on with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Letter {
    /// The address of the page to accept it.
    Invitation(String),
    /// A code that proves the address.
    Code(String),
    /// The address of the page to set a new password.
    WayBack(String),
    /// Why there is none.
    NoWayBack(String),
}

/// Writes to people.
#[async_trait]
pub trait Post: Send + Sync {
    /// Tells people about their account. The change has happened already, so
    /// this never fails; and it does not wait for the mail server.
    async fn tell(&self, t: TenantId, to: Reader, news: News);
    /// Refuses if no mail can go out at the moment. Asked before something is
    /// begun that is worth nothing without its letter.
    async fn ready(&self) -> Result<()>;
    /// Does not wait for the mail server either, so that nobody can measure
    /// whether there was a letter.
    async fn send(&self, site: &Site, to: &str, letter: Letter) -> Result<()>;
}
