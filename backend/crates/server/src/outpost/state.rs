//! What an outpost keeps: one JSON file, replaced as a whole. It holds the key of
//! this outpost and what concerns its hosts, and no password hash, no seed and no
//! signing key of idp (T20). Whatever asks reads from memory.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use idp_core::kernel::{Kind, Result, refusal};
use idp_kit::KeyStore;
use idp_kit::guard::StoreError;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// How the file is written.
const FORMAT: u32 = 1;

/// All that stands in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub format: u32,
    /// The connection with idp, as the kit writes it. **The private key is in it.**
    pub own: Option<String>,
    /// Which outpost at which idp the rest is about.
    pub of: String,
    /// What idp said last about the hosts,
    pub told: Option<Told>,
    /// and when it was asked last and that was still so, by our own clock. Up to a
    /// minute old here.
    pub told_at: i64,
    /// What the watch of the kit knows of each host's sessions, by its program.
    pub watches: BTreeMap<String, String>,
    /// By the hash of the cookie: whoever reads the file cannot use one.
    pub sessions: BTreeMap<String, Session>,
}

/// Somebody is signed in to a host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// The program that the host is.
    pub program: String,
    /// The session at idp.
    pub sid: String,
    pub sub: String,
    pub since: i64,
}

/// What idp answers when an outpost asks for its hosts
/// (specs/005-outposts/contracts/http.md).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub epoch: i64,
    pub version: i64,
    pub name: String,
    pub hosts: Vec<Host>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Host {
    #[serde(rename = "client_id")]
    pub program: String,
    pub host: String,
    pub name: String,
    #[serde(default)]
    pub free: Vec<String>,
    #[serde(default)]
    pub headers: Names,
    #[serde(default)]
    pub sensitive: bool,
    #[serde(default)]
    pub people: BTreeMap<String, Visitor>,
}

/// Names of headers that the app reads. Empty: none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Names {
    pub user: String,
    pub name: String,
    pub email: String,
    pub groups: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Visitor {
    pub user: String,
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub groups: Vec<String>,
}

impl Told {
    pub fn at(&self) -> (i64, i64) {
        (self.epoch, self.version)
    }
}

pub struct State {
    file: PathBuf,
    kept: RwLock<Arc<Kept>>,
    /// One writes after the other.
    writing: Mutex<()>,
}

impl State {
    /// Reads the file, or begins with an empty one.
    pub fn open(file: &Path) -> Result<State> {
        let wrong = |why: &str| {
            let text = format!("{} {why}", file.display());
            refusal(Kind::Invalid, text)
        };
        let mut kept = match fs::read(file) {
            Ok(text) => serde_json::from_slice::<Kept>(&text)
                .map_err(|_| wrong("is not the file of an outpost"))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Kept::default(),
            Err(e) => return Err(wrong(&format!("cannot be read: {e}"))),
        };
        if kept.format == 0 && file.exists() {
            return Err(wrong("is not the file of an outpost"));
        }
        if kept.format > FORMAT {
            return Err(wrong("was written by a newer version"));
        }
        kept.format = FORMAT;
        // Whether it can write shows now, not when it matters.
        replace(file, &serde_json::to_vec(&kept)?)
            .map_err(|e| wrong(&format!("cannot be written: {e}")))?;
        Ok(State {
            file: file.to_owned(),
            kept: RwLock::new(Arc::new(kept)),
            writing: Mutex::default(),
        })
    }

    pub fn now(&self) -> Arc<Kept> {
        let kept = self.kept.read().unwrap_or_else(PoisonError::into_inner);
        kept.clone()
    }

    /// Changes what is kept, first in the file and then here. If `change` says
    /// false, nothing is.
    pub async fn change(&self, change: impl FnOnce(&mut Kept) -> bool) -> io::Result<bool> {
        let _alone = self.writing.lock().await;
        let mut next = Kept::clone(&self.now());
        if !change(&mut next) {
            return Ok(false);
        }
        let (file, text) = (self.file.clone(), serde_json::to_vec(&next)?);
        tokio::task::spawn_blocking(move || replace(&file, &text)).await??;
        let kept = self.kept.write();
        *kept.unwrap_or_else(PoisonError::into_inner) = Arc::new(next);
        Ok(true)
    }
}

/// The whole file or nothing of it, also if the power goes. Nobody else on the
/// machine may read it.
fn replace(file: &Path, text: &[u8]) -> io::Result<()> {
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    // One that is left keeps the rights that it has.
    let _ = fs::remove_file(&part);
    let mut open = OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let mut f: File = open.open(&part)?;
    f.write_all(text)?;
    f.sync_all()?;
    fs::rename(&part, file)?;
    #[cfg(unix)]
    if let Some(dir) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// One of the texts of the kit, in the file.
pub struct Slot {
    pub state: Arc<State>,
    /// The program whose sessions it is about. None: the connection.
    pub of: Option<String>,
}

impl Slot {
    fn read(&self, kept: &Kept) -> Option<String> {
        match &self.of {
            None => kept.own.clone(),
            Some(program) => kept.watches.get(program).cloned(),
        }
    }
}

impl KeyStore for Slot {
    async fn load(&self) -> std::result::Result<Option<String>, StoreError> {
        Ok(self.read(&self.state.now()))
    }

    async fn swap(
        &self,
        before: Option<&str>,
        after: &str,
    ) -> std::result::Result<bool, StoreError> {
        let done = self.state.change(|kept| {
            if self.read(kept).as_deref() != before {
                return false;
            }
            match &self.of {
                None => kept.own = Some(after.to_owned()),
                Some(program) => {
                    let told = kept.told.iter().flat_map(|t| &t.hosts);
                    if !told.into_iter().any(|h| h.program == *program) {
                        // It was taken away meanwhile, and nothing of it stays.
                        return false;
                    }
                    kept.watches.insert(program.clone(), after.to_owned());
                }
            }
            true
        });
        Ok(done.await?)
    }
}
