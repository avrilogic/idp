use super::{Outpost, Picture};
use crate::kernel::{Note, Origin, Result, TenantId, Time, Uuid, async_trait};

/// Of keys and of what an outpost was told.
pub type Hash = fn(&str) -> Vec<u8>;

/// Keeps outposts and what they guard. Every method is one transaction. What
/// belongs to another tenant is not there.
#[async_trait]
pub trait Store: Send + Sync {
    /// By name.
    async fn outposts(&self, t: TenantId) -> Result<Vec<Outpost>>;
    async fn outpost(&self, t: TenantId, id: Uuid) -> Result<Option<Outpost>>;
    /// The one whose line has this hash, open or not.
    async fn with_line(&self, t: TenantId, hash: &[u8]) -> Result<Option<Outpost>>;
    async fn with_key(&self, t: TenantId, key: &str) -> Result<Option<Outpost>>;
    async fn add(&self, o: &Outpost, note: &Note) -> Result<()>;
    /// Saves it and its hosts; `Kind::Conflict` if somebody was faster,
    /// `Kind::Exists` if another one guards one of the hosts. A host that is not
    /// there any more stays gone.
    async fn save(&self, o: &Outpost, note: &Note) -> Result<()>;
    /// Saves one that has just joined. From then on its key is the one of each
    /// program that it guards, and none that they had before counts;
    /// `Kind::Conflict` as above.
    async fn join(&self, o: &Outpost, note: &Note) -> Result<()>;
    /// Removes it, the programs that it guards, and with them whoever is signed
    /// in there; `Kind::NotFound` if there is none.
    async fn remove(&self, t: TenantId, id: Uuid, note: &Note) -> Result<()>;
    /// What the outpost with this key has to know, and the number of this state.
    /// It goes up when `hash` of its text is another one than the last time. Two
    /// at once come one after the other, so that no older state gets a higher
    /// number. Notes when it asked, and what it runs.
    async fn tell(
        &self,
        t: TenantId,
        key: &str,
        (now, software): (Time, &str),
        hash: Hash,
    ) -> Result<Option<(i64, Picture)>>;
}

/// A program for a host.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProgram<'a> {
    pub name: &'a str,
    pub host: &'a str,
    /// The address before its paths.
    pub origin: String,
    /// It proves itself with it.
    pub key: &'a str,
}

/// The programs that people sign in to: another module.
#[async_trait]
pub trait Programs: Send + Sync {
    /// Adds one that nobody may use yet, and returns its id; `Kind::Exists` if
    /// there is one for this host.
    async fn add(&self, t: TenantId, origin: &Origin, new: NewProgram<'_>) -> Result<String>;
    async fn remove(&self, t: TenantId, origin: &Origin, id: &str) -> Result<()>;
}
