//! Outposts: idp in another role, beside a reverse proxy, that signs people in
//! to apps without a login of their own (docu/outposts.md).
//!
//! [`Outpost`] is the aggregate: a name, a key and the hosts it guards. Each
//! host is a program at idp, with everything that belongs to one; who may use it
//! is said there.

mod free;
mod model;
mod ports;

use std::fmt::{self, Write};
use std::sync::Arc;

use crate::kernel::{By, Clock, Ids, Kind, Origin, Result, TenantId, Uuid, refusal};

pub use free::{Free, is_free};
pub use model::{Data, Headers, Host, Joined, LINE_LENGTH, Line, Outpost, Settings, origin};
pub use ports::{Hash, NewProgram, Programs, Store};

/// Bytes of what an outpost may say about its version.
const MAX_SOFTWARE: usize = 64;
/// More are a mistake.
const MAX_OUTPOSTS: usize = 50;

/// The use cases of outposts.
pub struct Service {
    pub store: Arc<dyn Store>,
    pub programs: Arc<dyn Programs>,
    pub new_token: fn() -> String,
    pub hash: Hash,
    /// Which life of idp this is (docu/confirmed-sign-in.md).
    pub epoch: i64,
    pub now: Clock,
    pub new_id: Ids,
}

/// Which state an outpost has. A higher one is newer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    pub epoch: i64,
    pub version: i64,
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.epoch, self.version)
    }
}

/// Somebody who has been at a host and may use it: what goes into the headers.
#[derive(Clone, Debug, PartialEq)]
pub struct Visitor {
    pub id: Uuid,
    pub name: String,
    pub username: Option<String>,
    pub email: String,
    /// Those of their groups that may use it, and no others.
    pub groups: Vec<String>,
}

impl Visitor {
    /// What an app calls them. A username never has an `@`, so nobody gets the
    /// address of somebody else as their name.
    pub fn user(&self) -> &str {
        self.username.as_deref().unwrap_or(&self.email)
    }
}

/// All that an outpost has to know (T20).
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub id: Uuid,
    pub name: String,
    pub hosts: Vec<(Host, Vec<Visitor>)>,
}

impl Picture {
    /// The same text for the same content.
    pub fn text(&self) -> String {
        let mut text = String::new();
        // Writing into a text does not fail.
        let _ = write!(text, "{self:?}");
        text
    }
}

/// The answer to an outpost that asks for its hosts.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    New(At, Picture),
    /// It has the newest.
    Same(At),
    /// Nobody has this key.
    Unknown,
}

impl Service {
    pub async fn outposts(&self, t: TenantId) -> Result<Vec<Outpost>> {
        self.store.outposts(t).await
    }

    pub async fn outpost(&self, t: TenantId, id: Uuid) -> Result<Outpost> {
        let found = self.store.outpost(t, id).await?;
        found.ok_or_else(|| refusal(Kind::NotFound, "there is no such outpost"))
    }

    /// Adds one and returns the key for its line. Nobody can read it again.
    pub async fn add(&self, t: TenantId, by: &Origin, name: &str) -> Result<(Outpost, String)> {
        if self.outposts(t).await?.len() >= MAX_OUTPOSTS {
            return Err(refusal(Kind::Exhausted, "there are 50 outposts already"));
        }
        let (now, key) = ((self.now)(), self.key());
        let new = Outpost::new((t, (self.new_id)()), name, (self.hash)(&key), now)?;
        let note = by.note(now, "outpost.add", "outpost", new.data().id);
        self.store.add(&new, &note).await?;
        Ok((new, key))
    }

    /// Makes another line for it. Whoever uses it is the outpost from then on.
    pub async fn new_line(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<(Outpost, String)> {
        let mut o = self.outpost(t, id).await?;
        let (now, key) = ((self.now)(), self.key());
        o.open((self.hash)(&key), now);
        let note = by.note(now, "outpost.new_line", "outpost", id);
        self.store.save(&o, &note).await?;
        Ok((o, key))
    }

    /// What every pairing key begins with, so that one is recognised where it
    /// does not belong.
    fn key(&self) -> String {
        format!("idpp_{}", (self.new_token)())
    }

    /// Lets it guard a host, and returns the program that it is. Nobody may use
    /// it yet.
    pub async fn guard(
        &self,
        t: TenantId,
        by: &Origin,
        id: Uuid,
        (name, host): (&str, &str),
        new: Settings,
    ) -> Result<String> {
        let mut o = self.outpost(t, id).await?;
        let host = model::host_of(host)?;
        let (free, headers) = new.checked()?;
        let key = o.key()?.to_owned();
        for other in self.outposts(t).await? {
            other.data().is_apart(&host)?;
        }
        let program = NewProgram {
            name,
            host: &host,
            origin: origin(&host),
            key: &key,
        };
        let program = self.programs.add(t, by, program).await?;
        let guarded = Host {
            program: program.clone(),
            name: name.to_owned(),
            host,
            free,
            headers,
            sensitive: new.sensitive,
        };
        let mut note = by.note((self.now)(), "outpost.guard", "client", &program);
        note.after = Some(format!("outpost:{id}; {}", describe(&guarded)));
        let done = match o.guard(guarded) {
            Ok(()) => self.store.save(&o, &note).await,
            no => no,
        };
        if done.is_err() {
            // Else a program is left that nobody guards.
            self.programs.remove(t, by, &program).await?;
        }
        done.map(|()| program)
    }

    /// Changes how it guards a host, if nobody changed the outpost since it was
    /// read.
    pub async fn change(
        &self,
        t: TenantId,
        by: &Origin,
        (id, version): (Uuid, i64),
        program: &str,
        new: Settings,
    ) -> Result<()> {
        let mut o = self.outpost(t, id).await?;
        if o.data().version != version {
            let text = "this outpost was changed in the meantime; load it again";
            return Err(refusal(Kind::Conflict, text));
        }
        let before = describe(o.host(program)?);
        o.change(program, new)?;
        let mut note = by.note((self.now)(), "outpost.change", "client", program);
        (note.before, note.after) = (Some(before), Some(describe(o.host(program)?)));
        self.store.save(&o, &note).await
    }

    /// Takes a host away: the program goes, and whoever is signed in there.
    pub async fn leave(&self, t: TenantId, by: &Origin, id: Uuid, program: &str) -> Result<()> {
        self.outpost(t, id).await?.host(program)?;
        self.programs.remove(t, by, program).await
    }

    /// Removes it with all of its hosts (T20).
    pub async fn remove(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let o = self.outpost(t, id).await?;
        let mut note = by.note((self.now)(), "outpost.remove", "outpost", id);
        let hosts: Vec<&str> = o.data().hosts.iter().map(|h| h.host.as_str()).collect();
        note.before = Some(format!("hosts {}", hosts.join(" ")));
        self.store.remove(t, id, &note).await
    }

    /// Whether somebody with this key, or with this line, has anything to ask
    /// here. Reads only: anybody can make keys.
    pub async fn knows(&self, t: TenantId, key: &str, line: Option<&str>) -> Result<bool> {
        if self.store.with_key(t, key).await?.is_some() {
            return Ok(true);
        }
        let Some(line) = line else { return Ok(false) };
        Ok(self.store.with_line(t, &(self.hash)(line)).await?.is_some())
    }

    /// Takes in an outpost that has proved this key and brings a line. One that
    /// is known by its key gets the same answer again: the first may have got
    /// lost. None: it does not belong here.
    pub async fn join(
        &self,
        t: TenantId,
        key: &str,
        line: Option<&str>,
        from: &str,
    ) -> Result<Option<Outpost>> {
        if let Some(known) = self.store.with_key(t, key).await? {
            return Ok(Some(known));
        }
        let Some(line) = line else { return Ok(None) };
        let now = (self.now)();
        let found = self.store.with_line(t, &(self.hash)(line)).await?;
        let Some(mut o) = found else { return Ok(None) };
        if !o.join(key.to_owned(), now) {
            return Ok(None);
        }
        let by = Origin::new(By::Stranger, from);
        let note = by.note(now, "outpost.join", "outpost", o.data().id);
        match self.store.join(&o, &note).await {
            // Of two at once the first has won. It may have been the same one.
            Err(e) if e.kind() == Some(Kind::Conflict) => self.store.with_key(t, key).await,
            done => done.map(|()| Some(o)),
        }
    }

    /// What is new for the outpost with this key.
    pub async fn tell(
        &self,
        t: TenantId,
        key: &str,
        has: Option<At>,
        software: &str,
    ) -> Result<Told> {
        let fits = software.len() <= MAX_SOFTWARE && !software.contains(char::is_control);
        let software = if fits { software } else { "" };
        let asked = ((self.now)(), software);
        let Some((version, picture)) = self.store.tell(t, key, asked, self.hash).await? else {
            return Ok(Told::Unknown);
        };
        let at = At {
            epoch: self.epoch,
            version,
        };
        Ok(match has {
            Some(has) if has == at => Told::Same(at),
            _ => Told::New(at, picture),
        })
    }
}

/// How a host is guarded, for the log: what decides over its safety.
fn describe(h: &Host) -> String {
    let free: Vec<&str> = h.free.iter().map(Free::text).collect();
    let n = &h.headers;
    let names = [&n.user, &n.name, &n.email, &n.groups].map(|n| match n.as_str() {
        "" => "-",
        name => name,
    });
    format!(
        "free {}; headers {}{}",
        if free.is_empty() {
            "nothing".to_owned()
        } else {
            free.join(" ")
        },
        names.join(" "),
        if h.sensitive { "; sensitive" } else { "" },
    )
}
