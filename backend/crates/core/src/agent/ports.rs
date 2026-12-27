use std::collections::BTreeSet;

use super::{Access, Code, Key, Level, Refresh, Request, Wish};
use crate::kernel::{Note, Result, TenantId, Time, Uuid, async_trait};

/// A program where keys of somebody work, and what can be done there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// E.g. `https://notes.example.org`: where it lies, for the `resource` of
    /// an app.
    pub origins: BTreeSet<String>,
    pub actions: Vec<Action>,
    /// Who can give a role, by name.
    pub help: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub title: String,
    /// The lowest level that covers it. None: it manages, and is only ever
    /// chosen by name.
    pub level: Option<Level>,
    /// Whether a key can do it at all.
    pub for_keys: bool,
    /// Whether the owner can do it now.
    pub mine: bool,
    /// The titles of the roles that contain it.
    pub roles: Vec<String>,
}

impl Place {
    pub(super) fn action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.name == name)
    }
}

/// Knows the programs and what people may do there.
#[async_trait]
pub trait Programs: Send + Sync {
    /// Those that let somebody in and understand keys. None for whoever cannot
    /// sign in.
    async fn places(&self, t: TenantId, person: Uuid) -> Result<Vec<Place>>;
}

/// What an app says about itself at the address that is its name
/// (draft-ietf-oauth-client-id-metadata-document). Anybody can write one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub client_id: String,
    pub name: Option<String>,
    pub redirects: Vec<String>,
    /// How it proves itself. None: it does not say.
    pub auth_method: Option<String>,
}

#[async_trait]
pub trait Documents: Send + Sync {
    /// Fetches it from a public address, and from no other (T48). A refusal says
    /// to the person what is wrong with it.
    async fn fetch(&self, address: &str) -> Result<Document>;
}

pub trait Secrets: Send + Sync {
    /// 256 bits that nobody guesses.
    fn new_secret(&self) -> [u8; 32];
    /// The same as a word, for codes.
    fn new_token(&self) -> String;
    fn hash(&self, text: &str) -> Vec<u8>;
    /// What belongs to a verifier by S256 (RFC 7636).
    fn challenge(&self, verifier: &str) -> String;
}

/// What the owner hears by mail.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// A key of this name.
    Made(String),
    /// It may do more now, or goes on for longer.
    Widened(String),
    /// Whoever has it now may be somebody else.
    NewSecret(String),
    /// By this name, and the host its app comes from.
    Connected(String, String),
    /// It asks for something that it may not do.
    Wishes(String),
    /// Its secret came back a second time.
    CutOff(String),
}

#[async_trait]
pub trait Post: Send + Sync {
    /// What cannot be sent is tried again by whoever sends it.
    async fn tell(&self, t: TenantId, owner: Uuid, news: News);
}

/// What becomes of a key with its next version.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved<'a> {
    pub key: &'a Key,
    /// The wish that the change fulfils.
    pub wish: Option<Uuid>,
}

/// Keeps keys and what belongs to them. Every method is one transaction, and
/// what changes a key is written into the log in the same one.
#[async_trait]
pub trait Store: Send + Sync {
    /// Those of somebody, the newest first; also ended ones, for a while.
    async fn of_owner(&self, t: TenantId, owner: Uuid) -> Result<Vec<Key>>;
    /// Those that may do something in a program, with the names of the owners.
    async fn of_program(&self, t: TenantId, program: &str) -> Result<Vec<(Key, String)>>;
    async fn key(&self, t: TenantId, id: Uuid) -> Result<Option<Key>>;
    /// `Kind::Exists` if its owner has one of this name.
    async fn insert(&self, key: &Key, note: &Note) -> Result<()>;
    /// `Kind::Conflict` if it is another version by now; `Kind::Exists` as above.
    async fn save(&self, saved: &Saved<'_>, note: &Note) -> Result<()>;
    /// Forgets it with all that belongs to it. False: it was gone.
    async fn end(&self, t: TenantId, id: Uuid, note: &Note) -> Result<bool>;
    /// Which key this text is, if it has not ended and its owner can sign in.
    async fn holder(&self, t: TenantId, id: Uuid, hash: &[u8], now: Time) -> Result<Option<Key>>;
    /// Notes that these worked in a program. Unknown ones are none.
    async fn used(&self, t: TenantId, program: &str, keys: &[Uuid], now: Time) -> Result<()>;

    async fn keep_request(&self, r: &Request) -> Result<()>;
    /// A request of this browser that is not over.
    async fn request(
        &self,
        t: TenantId,
        hash: &[u8],
        browser: &[u8],
        now: Time,
    ) -> Result<Option<Request>>;
    /// Counts that somebody wants its document read, and how often that was.
    async fn try_app(&self, r: &Request) -> Result<i32>;
    /// The document was read, and calls the app this.
    async fn name_app(&self, r: &Request, name: &str) -> Result<()>;
    /// The answer is no. False: it was given before.
    async fn drop_request(&self, r: &Request) -> Result<bool>;
    /// The answer is yes: the request goes, the connection and its code come.
    /// `Kind::Conflict` if it was given before; `Kind::Exists` as above.
    async fn connect(&self, r: &Request, key: &Key, code: &Code, note: &Note) -> Result<()>;
    /// None also as long as the owner cannot sign in.
    async fn code(&self, t: TenantId, hash: &[u8]) -> Result<Option<Code>>;
    /// Gives the first tokens for a code. False: somebody was faster.
    async fn redeem(&self, code: &Code, pair: &Pair, now: Time) -> Result<bool>;
    /// None also as long as the owner cannot sign in.
    async fn refresh(&self, t: TenantId, hash: &[u8]) -> Result<Option<Refresh>>;
    /// Gives new tokens for an old one, which counts as used from the first time
    /// on.
    async fn rotate(&self, old: &Refresh, pair: &Pair, now: Time) -> Result<Rotated>;

    /// The wishes of the keys of somebody that have no answer yet.
    async fn wishes(&self, t: TenantId, owner: Uuid) -> Result<Vec<Wish>>;
    /// All of a key, also those with an answer.
    async fn wishes_of(&self, t: TenantId, key: Uuid) -> Result<Vec<Wish>>;
    /// Counts that a key asks for something, and how often it did in this hour.
    async fn count_wish(&self, t: TenantId, key: Uuid, now: Time) -> Result<i32>;
    async fn add_wish(&self, t: TenantId, wish: &Wish, note: &Note) -> Result<Added>;
    /// Keeps the no for a while, so that nobody is asked again. False: it is
    /// gone.
    async fn refuse_wish(&self, t: TenantId, id: Uuid, now: Time, note: &Note) -> Result<bool>;

    /// Drops what is over.
    async fn tidy(&self, t: TenantId, now: Time) -> Result<()>;
}

/// What became of a refresh token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotated {
    Done,
    /// The connection is gone.
    Gone,
    /// Another one that was given for the same token was used before: two go on
    /// with one connection.
    Twice,
    /// There were [`super::REFRESHES_AN_HOUR`] already.
    TooMany,
}

/// What became of a wish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// It waits, and no other one of its key does.
    First,
    /// It waits beside others.
    More,
    /// It has an answer already, or waits.
    Known,
    /// [`super::MAX_OPEN`] wait already.
    TooMany,
}

/// The tokens that a connection gets together, by their hashes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub access: Access,
    pub refresh: Vec<u8>,
}
