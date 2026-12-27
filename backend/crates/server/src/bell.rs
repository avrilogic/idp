//! Questions that wait until something is new: a bell that the database rings,
//! and how many may wait at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use idp_core::kernel::{Result, TenantId};
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::db::Db;

/// So many questions of one program may wait: two of it while a new version
/// starts, and some room (T28).
const MAX_WAITING: usize = 4;
/// How long until the database is asked again to say when something changes.
const PATIENCE: Duration = Duration::from_secs(10);

/// Rings when the database says something on a channel.
#[derive(Clone)]
pub struct Bell {
    channel: &'static str,
    /// For a tenant; none: for all.
    rings: broadcast::Sender<Option<TenantId>>,
    stopped: watch::Sender<bool>,
}

impl Bell {
    pub fn new(channel: &'static str) -> Bell {
        Bell {
            channel,
            rings: broadcast::Sender::new(64),
            stopped: watch::Sender::new(false),
        }
    }

    /// Lets everybody go who waits, now and from now on.
    pub fn stop(&self) {
        self.stopped.send_replace(true);
    }

    /// Runs as long as the service does.
    pub async fn listen(&self, db: &Db) {
        loop {
            let Err(e) = self.hear(db).await;
            tracing::warn!(error = %e, channel = self.channel, "programs hear of news when they ask, until the database answers again");
            tokio::time::sleep(PATIENCE).await;
        }
    }

    async fn hear(&self, db: &Db) -> Result<std::convert::Infallible> {
        let mut ear = db.listen(self.channel).await?;
        // Something may have changed while nobody listened.
        let _ = self.rings.send(None);
        loop {
            let t = TenantId(ear.next().await?.parse()?);
            // Nobody waits: that is no failure.
            let _ = self.rings.send(Some(t));
        }
    }

    pub fn ear(&self) -> Ear {
        Ear {
            rings: self.rings.subscribe(),
            stopped: self.stopped.subscribe(),
        }
    }
}

pub struct Ear {
    rings: broadcast::Receiver<Option<TenantId>>,
    stopped: watch::Receiver<bool>,
}

impl Ear {
    /// Waits for the bell; false: it is time to go.
    pub async fn hears(&mut self, t: TenantId, until: Instant) -> bool {
        let rings = async {
            loop {
                match self.rings.recv().await {
                    Ok(Some(other)) if other != t => {}
                    // Also when there were more rings than it could hear.
                    _ => return,
                }
            }
        };
        tokio::select! {
            () = rings => true,
            () = tokio::time::sleep_until(until) => false,
            _ = self.stopped.wait_for(|stopped| *stopped) => false,
        }
    }
}

pub type Waiting = Arc<Mutex<HashMap<(TenantId, String), usize>>>;

/// One question that waits. It counts until it is dropped, also when the
/// program hangs up.
pub struct Place {
    all: Waiting,
    of: (TenantId, String),
}

impl Place {
    pub fn take(all: &Waiting, of: (TenantId, String)) -> Option<Place> {
        let mut counts = all.lock().unwrap_or_else(|e| e.into_inner());
        let count = counts.entry(of.clone()).or_default();
        if *count == MAX_WAITING {
            return None;
        }
        *count += 1;
        let all = all.clone();
        Some(Place { all, of })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut counts = self.all.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = counts.get_mut(&self.of) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.of);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_may_wait() {
        let all = Waiting::default();
        let of = |name: &str| (TenantId(uuid::Uuid::nil()), name.to_owned());
        let places: Vec<_> = (0..4).map(|_| Place::take(&all, of("wiki"))).collect();
        assert!(places.iter().all(Option::is_some));
        assert!(Place::take(&all, of("wiki")).is_none());
        assert!(Place::take(&all, of("other")).is_some());
        drop(places);
        assert!(all.lock().unwrap().is_empty());
        assert!(Place::take(&all, of("wiki")).is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn the_bell() {
        let (bell, start) = (Bell::new("x"), Instant::now());
        let (mine, other) = (TenantId(uuid::Uuid::max()), TenantId(uuid::Uuid::nil()));
        let until = start + Duration::from_secs(25);
        let mut ear = bell.ear();
        bell.rings.send(Some(other)).unwrap();
        bell.rings.send(Some(mine)).unwrap();
        assert!(ear.hears(mine, until).await);
        bell.rings.send(None).unwrap();
        assert!(ear.hears(mine, until).await);
        assert_eq!(start.elapsed(), Duration::ZERO);
        // More than it holds, and all of them for others: it looks once too often.
        (0..100).for_each(|_| assert!(bell.rings.send(Some(other)).is_ok()));
        assert!(ear.hears(mine, until).await);
        let mut late = bell.ear();
        assert!(!late.hears(mine, until).await);
        assert_eq!(start.elapsed(), Duration::from_secs(25));
        bell.stop();
        assert!(!bell.ear().hears(mine, until + PATIENCE).await);
        assert_eq!(start.elapsed(), Duration::from_secs(25));
    }
}
