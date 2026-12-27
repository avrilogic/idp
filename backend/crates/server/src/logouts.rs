//! Tells programs that somebody is signed out there, in the background: at
//! once when the database says so, and otherwise with the minute.

use std::sync::Arc;
use std::time::Duration;

use idp_core::kernel::{Duration as Span, TenantId};
use idp_core::provider::{Service, Site, Told};
use tokio::task::JoinSet;

use crate::db::Db;
use crate::sites::Sites;

/// So many programs are told at the same time: one that does not answer holds
/// up no other.
const AT_ONCE: usize = 8;
/// How long until the database is asked again to say when there is something.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Logouts {
    pub provider: Arc<Service>,
    pub sites: Sites,
}

impl Logouts {
    /// Tells everybody who is due. Waits for a program that failed if it is
    /// tried again within the minute.
    pub async fn deliver(&self, t: TenantId) {
        let issuer = match self.sites.origin_of(t).await {
            Ok(issuer) => issuer,
            Err(e) => return tracing::error!(error = %e, "the logouts of a tenant did not go out"),
        };
        let site = Site {
            tenant: t,
            issuer,
            may_ask: false,
        };
        loop {
            let work = (0..AT_ONCE).map(|_| {
                let (me, site) = (self.clone(), site.clone());
                async move { me.tell(&site).await }
            });
            let pauses = work.collect::<JoinSet<_>>().join_all().await;
            match pauses.into_iter().flatten().min() {
                Some(pause) if pause < Span::MINUTE => {
                    tokio::time::sleep(pause.unsigned_abs()).await;
                }
                _ => return,
            }
        }
    }

    /// Tells one after the other until nobody is left; returns the shortest
    /// pause after which one is tried again.
    async fn tell(&self, site: &Site) -> Option<Span> {
        let mut soonest = None;
        loop {
            match self.provider.tell_next(site).await {
                Ok(Told::Nobody) => return soonest,
                Ok(Told::Program) => {}
                Ok(Told::Failed { client, why, again }) => {
                    let again_in = again.map_or("never".to_owned(), |a| a.to_string());
                    tracing::warn!(client, error = %why, again_in, "a program did not take a logout");
                    soonest = soonest.into_iter().chain(again).min();
                }
                Err(e) => {
                    tracing::error!(error = %e, "the waiting logouts could not be read");
                    return soonest;
                }
            }
        }
    }

    /// Runs as long as the service does.
    pub async fn listen(&self, db: &Db) {
        loop {
            let Err(e) = self.hear(db).await;
            tracing::warn!(error = %e, "logouts go out with the minute until the database answers again");
            tokio::time::sleep(PATIENCE).await;
        }
    }

    async fn hear(&self, db: &Db) -> idp_core::kernel::Result<std::convert::Infallible> {
        let mut ear = db.listen("logouts").await?;
        loop {
            let t = TenantId(ear.next().await?.parse()?);
            let me = self.clone();
            tokio::spawn(async move { me.deliver(t).await });
        }
    }
}
