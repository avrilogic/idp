//! Serves UpstreamService.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::upstream::Service;

use crate::rpcx::{admin, id, to_connect};

/// Where the browser comes back to, below the tenant's address.
pub type Back = fn(&http::Extensions) -> String;

pub struct Handler {
    pub service: Arc<Service>,
    pub back: Back,
}

impl pb::UpstreamService for Handler {
    async fn list_upstreams(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListUpstreamsRequest>,
    ) -> ServiceResult<pb::ListUpstreamsResponse> {
        let all = self.service.settings(admin(&ctx)?.tenant).await;
        let all = all.map_err(to_connect)?.into_iter().map(|s| {
            let (id, client_id, people) = s.used.unwrap_or_default();
            pb::UpstreamSetting {
                issuer: s.known.issuer,
                name: s.known.name,
                id: if id.is_nil() {
                    String::new()
                } else {
                    id.to_string()
                },
                client_id,
                people,
                ..Default::default()
            }
        });
        Response::ok(pb::ListUpstreamsResponse {
            upstreams: all.collect(),
            redirect: (self.back)(ctx.extensions()),
            ..Default::default()
        })
    }

    async fn set_upstream(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetUpstreamRequest>,
    ) -> ServiceResult<pb::SetUpstreamResponse> {
        let (by, with) = (admin(&ctx)?, (r.client_id, r.client_secret));
        let done = self
            .service
            .set(by.tenant, &by.origin(), r.issuer, with)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetUpstreamResponse::default())
    }

    async fn remove_upstream(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveUpstreamRequest>,
    ) -> ServiceResult<pb::RemoveUpstreamResponse> {
        let (by, id) = (admin(&ctx)?, id(r.id)?);
        let done = self.service.remove(by.tenant, &by.origin(), id).await;
        done.map_err(to_connect)?;
        Response::ok(pb::RemoveUpstreamResponse::default())
    }
}
