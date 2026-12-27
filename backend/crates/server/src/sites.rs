//! The public address of a tenant, for requests and for what goes out without
//! one.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use idp_core::kernel::{Result, TenantId};
use idp_core::tenant::{Service, Tenant};

#[derive(Clone)]
pub struct Sites {
    pub tenants: Arc<Service>,
    /// For development only (`IDP_PLAIN_HTTP`).
    pub plain_http: bool,
    /// Whether anybody is served. Closed after a restore (`restore.rs`).
    pub open: Arc<AtomicBool>,
}

impl Sites {
    /// E.g. `https://id.example.org`.
    pub fn origin(&self, t: &Tenant) -> String {
        self.address(&t.host)
    }

    pub fn address(&self, host: &str) -> String {
        let scheme = if self.plain_http { "http" } else { "https" };
        format!("{scheme}://{host}")
    }

    pub async fn origin_of(&self, t: TenantId) -> Result<String> {
        Ok(self.origin(&self.tenants.by_id(t).await?))
    }
}
