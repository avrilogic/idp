//! Connects accounts with upstreams: modules do not know each other, so the
//! small port `account::Upstreams` is kept here.

use std::sync::Arc;

use idp_core::account::{self, Site, Vouched};
use idp_core::kernel::{Result, TenantId, Uuid, async_trait};
use idp_core::upstream::{Question, Service};

pub struct Upstreams(pub Arc<Service>);

/// The page that a browser comes back to.
pub fn back(site: &Site) -> String {
    format!("{}/upstream/callback", site.origin)
}

#[async_trait]
impl account::Upstreams for Upstreams {
    async fn all(&self, t: TenantId) -> Result<Vec<(Uuid, String)>> {
        self.0.usable(t).await
    }

    async fn ask(&self, site: &Site, upstream: Uuid, attempt: Uuid) -> Result<(String, String)> {
        let (back, state) = (back(site), attempt.to_string());
        let asked = self.0.ask(site.tenant, upstream, &back, &state).await?;
        let (address, q) = asked;
        let kept = (q.upstream.to_string(), q.nonce, q.verifier);
        Ok((address, serde_json::to_string(&kept)?))
    }

    async fn read(&self, site: &Site, asked: &str, code: &str) -> Result<Vouched> {
        let (upstream, nonce, verifier): (String, String, String) = serde_json::from_str(asked)?;
        let question = Question {
            upstream: upstream.parse()?,
            nonce,
            verifier,
        };
        let who = self
            .0
            .read(site.tenant, &back(site), &question, code)
            .await?;
        Ok(Vouched {
            upstream: question.upstream,
            subject: who.subject,
            shown: who.shown,
            name: who.name,
            email: who.email,
        })
    }
}
