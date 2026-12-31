//! Serves SettingsService: what administrators set for the tenant.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::tenant::Service;

use crate::rpcx::{admin, to_connect};

pub struct Handler(pub Arc<Service>);

impl pb::SettingsService for Handler {
    async fn get_settings(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetSettingsRequest>,
    ) -> ServiceResult<pb::GetSettingsResponse> {
        let t = self.0.by_id(admin(&ctx)?.tenant).await;
        let t = t.map_err(to_connect)?;
        Response::ok(pb::GetSettingsResponse {
            settings: pb::TenantSettings {
                name: t.name,
                open_sign_up: t.open_sign_up,
                programs_may_ask: t.programs_may_ask,
                gather_minutes: t.gather_minutes,
                ..Default::default()
            }
            .into(),
            host: t.host,
            internal_host: t.internal_host.unwrap_or_default(),
            ..Default::default()
        })
    }

    async fn change_settings(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChangeSettingsRequest>,
    ) -> ServiceResult<pb::ChangeSettingsResponse> {
        let (by, s) = (admin(&ctx)?, &r.settings);
        let done = self
            .0
            .change(
                by.tenant,
                &by.origin(),
                s.name,
                s.open_sign_up,
                s.programs_may_ask,
                s.gather_minutes,
            )
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::ChangeSettingsResponse::default())
    }
}
