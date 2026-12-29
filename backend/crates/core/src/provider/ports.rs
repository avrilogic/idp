use super::{
    AccessToken, Asking, Claims, Client, Code, Logout, OwnToken, Pairing, ServiceSession, Stored,
    Unheard, Visit,
};
use crate::kernel::{Algorithm, Note, Result, TenantId, Time, Uuid, async_trait};

/// Somebody gets a code for a program.
#[derive(Debug)]
pub struct Offer<'a> {
    /// The program as it was checked; if it changed since, nothing happens.
    pub client: &'a Client,
    /// The stored request this answers, if there is one. It is used up.
    pub request: Option<&'a [u8]>,
    pub session: &'a ServiceSession,
    pub code: &'a Code,
}

/// Keeps programs, requests, codes and tokens. Every method is one
/// transaction. What belongs to another tenant is not there.
///
/// Whenever a service session ends, whichever way, a [`Logout`] for the
/// program is kept in the same transaction, if it wants to hear of it.
#[async_trait]
pub trait Store: Send + Sync {
    /// Adds a program; `Kind::Exists` if the id is taken.
    async fn insert_client(&self, c: &Client, note: &Note) -> Result<()>;
    async fn client(&self, t: TenantId, id: &str) -> Result<Option<Client>>;
    /// All programs by name.
    async fn clients(&self, t: TenantId) -> Result<Vec<Client>>;
    /// Saves a program and ends the service sessions of everybody who may not
    /// use it any more, and what is on the way to an address that is gone;
    /// `Kind::Conflict` if somebody was faster.
    async fn save_client(&self, c: &Client, note: &Note) -> Result<()>;
    /// Removes a program and everything below it; `Kind::NotFound` if there is
    /// none.
    async fn remove_client(&self, t: TenantId, id: &str, note: &Note) -> Result<()>;
    /// How many accounts are connected with this program, and how many it still
    /// has by itself, if it says so.
    async fn connected(&self, t: TenantId, id: &str) -> Result<(i64, Option<i64>)>;

    async fn add_pairing(&self, p: &Pairing, note: &Note) -> Result<()>;
    /// The last first.
    async fn pairings(&self, t: TenantId) -> Result<Vec<Pairing>>;
    async fn pairing(&self, t: TenantId, id: Uuid) -> Result<Option<Pairing>>;
    /// The one whose key has this hash.
    async fn pairing_with_key(&self, t: TenantId, hash: &[u8]) -> Result<Option<Pairing>>;
    /// Saves what became of a key; `Kind::Conflict` if something did already.
    async fn save_pairing(&self, p: &Pairing, note: &Note) -> Result<()>;
    /// The program that signs with this key.
    async fn client_with_key(&self, t: TenantId, key: &str) -> Result<Option<Client>>;
    /// Uses a pairing key up, and adds the program or saves the one that it
    /// renews. `Kind::Conflict` if the key is not open any more or the program
    /// has changed, `Kind::Exists` if the id of a new one is taken.
    async fn connect(&self, p: &Pairing, c: &Client, note: &Note) -> Result<()>;

    /// Those that wait to be connected or were refused, the last first, without
    /// those whose time was over by `now`.
    async fn askings(&self, t: TenantId, now: Time) -> Result<Vec<Asking>>;
    /// Adds one, and drops those that are over. `Kind::Conflict` if there are not
    /// `beside` others any more, or its key or its code is taken.
    async fn add_asking(&self, a: &Asking, beside: usize, note: &Note) -> Result<()>;
    /// Saves what it says now, or that it was refused; `Kind::Conflict` if it was
    /// refused or connected already, or its code is taken.
    async fn save_asking(&self, a: &Asking, note: Option<&Note>) -> Result<()>;
    /// Drops it, and adds the program or saves the one that it `renews`.
    /// `Kind::Conflict` if it was refused or says something else by now or the
    /// program has changed, `Kind::Exists` if the id of a new one is taken.
    async fn approve(&self, a: &Asking, c: &Client, renews: bool, note: &Note) -> Result<()>;

    async fn keep_request(&self, r: &Stored) -> Result<()>;
    /// Opens a request for a browser, given by its hash. The first one has it
    /// from then on, until `until`. None if it is over, used or somebody
    /// else's.
    async fn open_request(
        &self,
        t: TenantId,
        reference: &[u8],
        browser: &[u8],
        now: Time,
        until: Time,
    ) -> Result<Option<Stored>>;

    /// Notes whose yes there is to what a request is for, and that the account
    /// administers something there. False if it is used or over.
    async fn agree(
        &self,
        t: TenantId,
        reference: &[u8],
        (account, administrative): (Uuid, bool),
        note: &Note,
    ) -> Result<bool>;

    /// `Kind::Conflict` if the browser's session has ended, the program has
    /// changed, the request is used or the person may not use it any more.
    async fn offer(&self, o: &Offer<'_>, note: &Note) -> Result<()>;
    async fn code(&self, t: TenantId, hash: &[u8]) -> Result<Option<(Code, ServiceSession)>>;
    /// Uses a code up: the service session lives until `until`, the token is
    /// valid. After a program connected itself, the first one proves that it
    /// works, and that is noted. False if the code was used or the session has ended.
    async fn redeem(
        &self,
        code: &Code,
        s: &ServiceSession,
        until: Time,
        token: &AccessToken,
    ) -> Result<bool>;
    /// Ends a service session, if it is still there.
    async fn end(&self, s: &ServiceSession, note: &Note) -> Result<()>;
    async fn service_session(&self, t: TenantId, id: Uuid) -> Result<Option<ServiceSession>>;
    async fn token(
        &self,
        t: TenantId,
        hash: &[u8],
    ) -> Result<Option<(AccessToken, ServiceSession)>>;
    async fn drop_token(&self, t: TenantId, hash: &[u8]) -> Result<()>;
    /// Keeps a token of a program. All of them end when the program is saved:
    /// a key that it had may be gone.
    async fn add_own_token(&self, t: TenantId, token: &OwnToken) -> Result<()>;
    async fn own_token(&self, t: TenantId, hash: &[u8]) -> Result<Option<OwnToken>>;
    /// Remembers something a program signed until it is over anyway. False if
    /// it was there before.
    async fn first_time(&self, t: TenantId, what: &[u8], until: Time) -> Result<bool>;

    /// Where somebody is signed in, the last first.
    async fn visits(&self, t: TenantId, account: Uuid) -> Result<Vec<Visit>>;
    /// Signs somebody out at a program, below one browser; `Kind::NotFound` if
    /// they are not signed in there.
    async fn end_visit(
        &self,
        t: TenantId,
        account: Uuid,
        (session, client): (Uuid, &str),
        note: &Note,
    ) -> Result<()>;

    /// The programs that ask for events and have not said yet that they know that
    /// somebody is signed out there.
    async fn unheard(&self, t: TenantId, account: Uuid) -> Result<Vec<Unheard>>;

    /// The next program that has to be told by now. Nobody else gets it until
    /// `again`.
    async fn next_logout(&self, t: TenantId, now: Time, again: Time) -> Result<Option<Logout>>;
    /// The program did not take it: counts the try and waits until then.
    async fn put_off_logout(&self, t: TenantId, sid: Uuid, until: Time) -> Result<()>;
    /// Nobody has to be told any more; the note says why, if it is not because
    /// they were.
    async fn drop_logout(&self, t: TenantId, sid: Uuid, note: Option<&Note>) -> Result<()>;

    /// Drops what is over.
    async fn tidy(&self, t: TenantId, now: Time) -> Result<()>;
}

/// What a program learns about somebody.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    pub username: Option<String>,
    /// The language that they read (BCP 47), if they said so.
    pub language: Option<String>,
    /// The address that this program knows; it is confirmed.
    pub email: String,
    /// All their groups, with their names.
    pub groups: Vec<(Uuid, String)>,
}

/// The accounts, as far as programs need them.
#[async_trait]
pub trait People: Send + Sync {
    /// Somebody, as this program sees them. None if there is no such account or
    /// it is not open.
    async fn person(&self, t: TenantId, account: Uuid, program: &str) -> Result<Option<Person>>;
    /// Ends a session at idp, if it is still there.
    async fn end_session(
        &self,
        t: TenantId,
        account: Uuid,
        session: Uuid,
        address: &str,
    ) -> Result<()>;
    /// Ends a session that is there for this program alone, as the password was
    /// typed in it. False: it is none.
    async fn end_typed(
        &self,
        t: TenantId,
        account: Uuid,
        (session, client): (Uuid, &str),
        address: &str,
    ) -> Result<bool>;
}

/// Random values and their hashes.
pub trait Secrets: Send + Sync {
    fn new_token(&self) -> String;
    /// Eight letters that people read out and type, as in RFC 8628, section 6.1.
    fn new_code(&self) -> String;
    /// What the store keeps of a token.
    fn hash(&self, text: &str) -> Vec<u8>;
    /// The hash of a PKCE verifier as the standard writes it (S256).
    fn challenge(&self, verifier: &str) -> String;
}

/// What an ID token of our own says.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub issuer: String,
    pub client: String,
    pub sid: Uuid,
}

/// What a program says about itself, signed with its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Assertion {
    pub issuer: String,
    pub subject: String,
    pub audience: Vec<String>,
    pub expires_at: i64,
    pub id: String,
}

/// What a program signed for one request (RFC 9449, 4.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Proven {
    /// Its public key, as [`Signer::plain_key`] writes it.
    pub key: String,
    pub method: String,
    pub address: String,
    pub made_at: i64,
    pub id: String,
}

/// What a token is for. It says so itself, so that nobody takes one for the
/// other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Id,
    Logout,
}

/// Signs, and checks signatures. A port because it needs a library.
#[async_trait]
pub trait Signer: Send + Sync {
    async fn sign(
        &self,
        t: TenantId,
        with: Algorithm,
        sort: Sort,
        claims: &Claims,
    ) -> Result<String>;
    /// Reads an ID token of this tenant, however old. None if it is not ours.
    async fn read_own(&self, t: TenantId, token: &str) -> Result<Option<Hint>>;
    /// Checks a public key of a program; returns how idp keeps it.
    fn read_key(&self, key: &str) -> Result<String>;
    /// The bare public half of an EC key on P-256, always written the same;
    /// refused if it is something else or a private one.
    fn plain_key(&self, key: &str) -> Result<String>;
    /// Reads what somebody signed with the key that stands in it. When and what
    /// for is not checked here. None if it was not signed with it.
    fn read_proof(&self, token: &str) -> Option<Proven>;
    /// Reads what one of these keys signed. Time and audience are not checked
    /// here. None if no key fits.
    fn read_assertion(&self, token: &str, keys: &[&str]) -> Option<Assertion>;
}

/// Calls programs.
#[async_trait]
pub trait Messenger: Send + Sync {
    /// Brings a logout token to a program. An error if it does not take it.
    async fn sign_out(&self, address: &str, token: &str) -> Result<()>;
}
