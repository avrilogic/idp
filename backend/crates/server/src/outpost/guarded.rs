//! The hosts of this outpost, each with its connection to idp and with the watch
//! of the kit, and who is signed in to them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::kernel::Result;
use idp_core::outpost::{Free, is_free, origin};
use idp_kit::watch::{Standing, Watch};
use idp_kit::{About, Connection, Idp, Kind, Log, Refusal, Trip};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use super::assertion::Signer;
use super::guide::{Answer, Guide, WAIT, clock, random};
use super::state::{Host, Kept, Session, Slot, State, Told, Visitor};

/// As long as a sign-in to a program lasts at idp, in seconds.
const LIFE: i64 = 30 * 24 * 60 * 60;
/// How often it looks whether it has joined.
const LOOKS: Duration = Duration::from_millis(500);
/// Between two questions that failed: 1 s, 2 s, 4 s … 30 s.
const APART: Duration = Duration::from_secs(1);
const APART_AT_MOST: Duration = Duration::from_secs(30);
/// idp does not know this outpost: it may have been restored from a backup.
const UNKNOWN: Duration = Duration::from_secs(60);

/// So many seconds a host goes on by what idp said about it: who may use it and
/// what is free. The same as the watch says of sessions (T21).
const FOR_SENSITIVE: i64 = 15 * 60;
const FOR_ANYTHING: i64 = 24 * 60 * 60;
/// The file is not written again for the time alone more often than that. It is
/// also how far a clock may be set back.
const WRITTEN_EVERY: i64 = 60;

/// A program at idp, connected.
struct Link {
    idp: Idp,
    watch: Watch,
}

/// A host as idp said it last.
pub struct Guarded {
    pub told: Host,
    /// The address before its paths.
    pub origin: String,
    free: Vec<Free>,
    link: Arc<Link>,
}

/// The way to idp.
struct Way {
    own: Connection,
    guide: Guide,
}

type Hosts = HashMap<String, Arc<Guarded>>;

pub struct Outpost {
    pub state: Arc<State>,
    pub signer: Signer,
    /// Joins, and keeps what it joined with. It is nobody's way to sign in.
    joins: Idp,
    way: RwLock<Option<Arc<Way>>>,
    hosts: RwLock<Arc<Hosts>>,
    /// Up to then what is known of the hosts was right, by our own clock.
    told_at: AtomicI64,
    /// One takes what idp says after the other.
    taking: Mutex<()>,
}

/// Why nobody can say whether somebody may in.
#[derive(Debug, PartialEq, Eq)]
pub struct Away;

/// What a proxy wants to know.
#[derive(Debug, PartialEq)]
pub enum Says {
    /// Let it through. Nobody: the path is free.
    Yes(Option<(String, Visitor)>),
    /// Nobody is signed in.
    SignIn,
    Away,
}

/// Why nobody was signed in.
pub struct Refused {
    pub kind: Kind,
    /// For the log.
    pub reason: String,
}

impl From<Refusal> for Refused {
    fn from(r: Refusal) -> Refused {
        Refused {
            kind: r.kind,
            reason: r.reason,
        }
    }
}

/// What stays of a cookie.
pub fn hash(cookie: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(cookie))
}

pub fn log(of: &str) -> Log {
    let of = of.to_owned();
    Arc::new(move |line| {
        if line.trouble {
            tracing::warn!(of, "{}", line.text);
        } else {
            tracing::info!(of, "{}", line.text);
        }
    })
}

impl Link {
    async fn open(own: &Connection, state: &Arc<State>, host: &Host) -> Result<Link> {
        let redirect = format!("{}/.idp/callback", origin(&host.host));
        let about = About {
            redirect,
            after_logout: None,
            backchannel_logout: None,
            name: None,
            software: "idp-outpost-host".into(),
            version: crate::VERSION.into(),
            accounts: vec![],
        };
        // idp has made it under the key that the outpost joined with.
        let own = Connection {
            client_id: host.program.clone(),
            ..own.clone()
        };
        let idp = Idp::known(own, about, log(&host.host)).await?;
        let kept = Slot {
            state: state.clone(),
            of: Some(host.program.clone()),
        };
        // There is nothing here that idp could ask for: `()`.
        let watch = Watch::with(&idp, (), kept, log(&host.host)).await?;
        Ok(Link { idp, watch })
    }
}

/// Which outpost this is, at which idp. The same one after it has joined anew.
fn name(own: &Connection) -> String {
    format!("{} at {}", own.client_id, own.issuer)
}

impl Guarded {
    pub fn is_free(&self, address: &str) -> bool {
        is_free(&self.free, address)
    }

    /// Where people sign in to this host. None: it is not connected at the
    /// moment.
    pub fn provider(&self) -> Option<Arc<idp_kit::Provider>> {
        self.link.idp.provider()
    }
}

impl Outpost {
    /// Begins with what is in the file, so that whoever is signed in goes on
    /// though idp is away.
    pub async fn open(state: Arc<State>, joins: Idp) -> Result<Outpost> {
        let outpost = Outpost {
            signer: Signer::new()?,
            joins,
            way: RwLock::default(),
            hosts: RwLock::default(),
            told_at: AtomicI64::new(state.now().told_at),
            taking: Mutex::default(),
            state,
        };
        if let Some(own) = outpost.joins.connection() {
            outpost.goes_by(own).await?;
            outpost.build(true).await?;
        }
        Ok(outpost)
    }

    fn way(&self) -> Option<Arc<Way>> {
        let way = self.way.read();
        way.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn hosts(&self) -> Arc<Hosts> {
        let hosts = self.hosts.read();
        hosts.unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn host(&self, name: &str) -> Option<Arc<Guarded>> {
        self.hosts().get(name).cloned()
    }

    /// The connection that it joined with.
    #[cfg(test)]
    pub fn joined(&self) -> Option<Connection> {
        self.joins.connection()
    }

    /// It has joined, and idp has said what it guards.
    pub fn is_ready(&self) -> bool {
        self.state.now().told.is_some()
    }

    /// Goes by this connection from now on.
    async fn goes_by(&self, own: Connection) -> Result<()> {
        if self.way().is_some_and(|way| way.own == own) {
            return Ok(());
        }
        let _alone = self.taking.lock().await;
        let name = name(&own);
        let another = |kept: &mut Kept| {
            // What another outpost was told is not for this one.
            let other = kept.of != name;
            if other {
                kept.told = None;
                kept.watches.clear();
                kept.sessions.clear();
                kept.of = name;
            }
            other
        };
        self.state.change(another).await?;
        let guide = Guide::new(&own)?;
        let way = self.way.write();
        let mut way = way.unwrap_or_else(PoisonError::into_inner);
        *way = Some(Arc::new(Way { own, guide }));
        Ok(())
    }

    /// Makes the hosts anew out of what is kept. Those that are there already
    /// keep their connection, unless `anew`.
    async fn build(&self, anew: bool) -> Result<()> {
        let Some(way) = self.way() else {
            return Ok(());
        };
        let (before, kept) = (self.hosts(), self.state.now());
        let mut hosts = Hosts::new();
        for told in kept.told.iter().flat_map(|t| &t.hosts) {
            // One that idp has refused does not try again by itself.
            let same = |h: &&Arc<Guarded>| {
                !anew && h.told.program == told.program && h.provider().is_some()
            };
            let link = match before.get(&told.host).filter(same) {
                Some(there) => there.link.clone(),
                None => Arc::new(Link::open(&way.own, &self.state, told).await?),
            };
            let guarded = Guarded {
                origin: origin(&told.host),
                // One that is no rule here is not free.
                free: told.free.iter().filter_map(|f| Free::new(f)).collect(),
                told: told.clone(),
                link,
            };
            hosts.insert(told.host.clone(), Arc::new(guarded));
        }
        let mut now = self.hosts.write().unwrap_or_else(PoisonError::into_inner);
        *now = Arc::new(hosts);
        Ok(())
    }

    /// Takes what idp said, unless we know something newer already (T23).
    pub async fn take(&self, told: Told) -> Result<()> {
        let _alone = self.taking.lock().await;
        let changed = self.state.change(|kept| {
            if kept.told.as_ref().is_some_and(|t| t.at() >= told.at()) {
                return false;
            }
            let stays = |program: &String| told.hosts.iter().any(|h| h.program == *program);
            kept.watches.retain(|program, _| stays(program));
            kept.sessions.retain(|_, s| stays(&s.program));
            kept.told = Some(told);
            true
        });
        if changed.await? {
            self.build(false).await?;
        }
        Ok(())
    }

    /// idp does not know this outpost any more: nothing of it goes on (T20).
    pub async fn forget_all(&self) -> Result<()> {
        let _alone = self.taking.lock().await;
        let gone = self.state.change(|kept| {
            let there = kept.told.take().is_some();
            kept.watches.clear();
            kept.sessions.clear();
            there
        });
        if gone.await? {
            tracing::warn!("idp does not know this outpost any more: its hosts are closed");
        }
        self.build(true).await
    }

    /// Whether what is known of the hosts is recent enough, also over a restart.
    fn knows_hosts(&self, sensitive: bool) -> bool {
        let most = if sensitive {
            FOR_SENSITIVE
        } else {
            FOR_ANYTHING
        };
        let age = clock() - self.told_at.load(Ordering::Relaxed);
        // One from the future was written by a clock that was wrong.
        (-WRITTEN_EVERY..=most).contains(&age)
    }

    /// What is known of the hosts was right at this moment.
    pub async fn right_as_of(&self, at: i64) -> Result<()> {
        self.told_at.store(at, Ordering::Relaxed);
        let kept = self.state.change(|kept| {
            let old = (at - kept.told_at).abs() >= WRITTEN_EVERY;
            if old {
                kept.told_at = at;
            }
            old
        });
        kept.await?;
        Ok(())
    }

    /// Asks idp once whether something is new. False: idp does not know us.
    async fn ask(&self, way: &Way, wait: u64) -> std::result::Result<bool, String> {
        let have = self.state.now().told.as_ref().map(Told::at);
        let began = clock();
        let done = match way.guide.ask(have, wait).await? {
            // It has been told what we know, and would have waited.
            Answer::New(told) if have.is_some_and(|have| told.at() <= have) => {
                return Err("idp answers with something older than what it has said before".into());
            }
            Answer::New(told) => self.take(told).await,
            Answer::Same if self.hosts().values().any(|h| h.provider().is_none()) => {
                let _alone = self.taking.lock().await;
                self.build(false).await
            }
            Answer::Same => Ok(()),
            Answer::Unknown => {
                let forgotten = self.forget_all().await;
                return forgotten.map(|()| false).map_err(|e| e.to_string());
            }
        };
        let done = match done {
            Ok(()) => self.right_as_of(began).await,
            no => no,
        };
        done.map(|()| true).map_err(|e| e.to_string())
    }

    /// Waits until it has joined anew, with a new line.
    async fn joins_anew(&self, before: &Connection) {
        while self.joins.connection().is_none_or(|own| own == *before) {
            tokio::time::sleep(LOOKS).await;
        }
    }

    /// Asks idp as long as the outpost runs.
    pub async fn listen(&self) {
        let (mut failed, mut said) = (0_u32, String::new());
        loop {
            let Some(now) = self.joins.connection() else {
                // It has not joined yet.
                tokio::time::sleep(LOOKS).await;
                continue;
            };
            let asked = async {
                let other = self.way().is_none_or(|way| way.own != now);
                if other {
                    self.goes_by(now.clone()).await.map_err(|e| e.to_string())?;
                    self.build(true).await.map_err(|e| e.to_string())?;
                }
                let way = self.way().ok_or("there is no way to idp")?;
                self.ask(&way, WAIT).await
            };
            let done = tokio::select! {
                done = asked => done,
                () = self.joins_anew(&now) => continue,
            };
            let pause = match done {
                Ok(true) => {
                    if failed > 0 {
                        tracing::info!("idp answers");
                    }
                    (failed, said) = (0, String::new());
                    continue;
                }
                Ok(false) => UNKNOWN,
                Err(why) => {
                    failed += 1;
                    if said != why {
                        tracing::warn!("no news about hosts: {why}");
                        said = why;
                    }
                    let most = APART * 2u32.saturating_pow(failed.min(6) - 1);
                    // Many outposts would come back at the same moment.
                    most.min(APART_AT_MOST)
                        .mul_f64(rand::random_range(0.5..1.0))
                }
            };
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                () = self.joins_anew(&now) => {}
            }
        }
    }

    /// Drops the sessions that are over, once a minute.
    pub async fn tidy(&self) {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let (kept, hosts) = (self.state.now(), self.hosts());
            let hosts: HashMap<&str, &Arc<Guarded>> = hosts
                .values()
                .map(|h| (h.told.program.as_str(), h))
                .collect();
            let mut over = vec![];
            for (cookie, s) in &kept.sessions {
                let goes_on = match hosts.get(s.program.as_str()) {
                    Some(host) if clock() - s.since < LIFE => {
                        host.link.watch.session(&s.sid).await != Standing::Over
                    }
                    _ => false,
                };
                if !goes_on {
                    over.push(cookie.clone());
                }
            }
            for cookie in over {
                self.end(&cookie).await;
            }
        }
    }

    /// Who sits at a browser with these cookies, if they may still use the host.
    pub async fn who<'a>(
        &self,
        host: &Guarded,
        cookies: impl Iterator<Item = &'a str>,
    ) -> std::result::Result<Option<(String, Visitor)>, Away> {
        let kept = self.state.now();
        for cookie in cookies {
            let Some(s) = kept.sessions.get(&hash(cookie)) else {
                continue;
            };
            // A cookie of another host opens nothing here (FR-403).
            if s.program != host.told.program || clock() - s.since >= LIFE {
                continue;
            }
            match host.link.watch.session(&s.sid).await {
                Standing::Goes { sensitive }
                    if (sensitive || !host.told.sensitive)
                        && self.knows_hosts(host.told.sensitive) => {}
                Standing::Goes { .. } | Standing::Rests => return Err(Away),
                Standing::Over | Standing::Closed => continue,
            }
            // Whoever may not use it any more is told so at idp.
            if let Some(who) = host.told.people.get(&s.sub) {
                return Ok(Some((s.sub.clone(), who.clone())));
            }
        }
        Ok(None)
    }

    /// May this request in?
    pub async fn asks<'a>(
        &self,
        host: &Guarded,
        address: &str,
        cookies: impl Iterator<Item = &'a str>,
    ) -> Says {
        match self.who(host, cookies).await {
            Ok(Some(who)) => Says::Yes(Some(who)),
            _ if host.is_free(address) => Says::Yes(None),
            Ok(None) => Says::SignIn,
            Err(Away) => Says::Away,
        }
    }

    /// Opens a session for whoever came back from idp, if idp says so itself, and
    /// returns its cookie. None: they may not use the host.
    pub async fn sign_in(
        &self,
        name: &str,
        trip: &Trip,
        answer: &str,
    ) -> std::result::Result<Option<String>, Refused> {
        let away = |reason: String| Refused {
            kind: Kind::Unavailable,
            reason,
        };
        let host = self.host(name).ok_or(away("the host is gone".into()))?;
        let provider = host.provider();
        let provider = provider.ok_or(away("the host is not connected".into()))?;
        let person = provider.finish(trip, answer).await?;
        host.link.watch.confirm(trip, &person).await?;
        // The headers have to be right from the first request on, and idp counts
        // among the people of a host whoever has been there.
        let way = self.way();
        let way = way.ok_or(away("there is no way to idp".into()))?;
        self.ask(&way, 0).await.map_err(away)?;
        let host = self.host(name).ok_or(away("the host is gone".into()))?;
        if !host.told.people.contains_key(&person.subject) {
            let _ = host.link.watch.forget(&person.session).await; // idp has ended it
            return Ok(None);
        }
        let cookie = random();
        let session = Session {
            program: host.told.program.clone(),
            sid: person.session,
            sub: person.subject,
            since: clock(),
        };
        let kept = self.state.change(|kept| {
            kept.sessions.insert(hash(&cookie), session);
            true
        });
        kept.await.map_err(|e| away(e.to_string()))?;
        Ok(Some(cookie))
    }

    /// Ends the session with this hash, here and with the next comparison at idp.
    pub async fn end(&self, hash: &str) {
        let kept = self.state.now();
        let Some(s) = kept.sessions.get(hash) else {
            return;
        };
        let hosts = self.hosts();
        let host = hosts.values().find(|h| h.told.program == s.program);
        if let Some(host) = host
            && let Err(e) = host.link.watch.forget(&s.sid).await
        {
            tracing::error!("a session has not ended: {e}");
            return;
        }
        let gone = self
            .state
            .change(|kept| kept.sessions.remove(hash).is_some());
        if let Err(e) = gone.await {
            tracing::error!("a session has not ended: {e}");
        }
    }
}
