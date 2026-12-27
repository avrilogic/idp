//! Serves HealthService.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;

use super::{Half, Health, Item, State};
use crate::rpcx::{admin, time, to_connect};

pub struct Handler(pub Arc<Health>);

fn item(i: Item) -> pb::HealthItem {
    pb::HealthItem {
        name: i.name.to_owned(),
        state: match i.state {
            State::Good => pb::HealthState::HEALTH_STATE_GOOD,
            State::Late => pb::HealthState::HEALTH_STATE_LATE,
            State::Off => pb::HealthState::HEALTH_STATE_OFF,
        }
        .into(),
        at: i.at.map(time).into(),
        count: i.count,
        ..Default::default()
    }
}

fn instance(h: Half) -> pb::Instance {
    pb::Instance {
        number: h.number.into(),
        writes: h.writes,
        ready: h.ready,
        version: h.version,
        problem: h.problem,
        ..Default::default()
    }
}

impl pb::HealthService for Handler {
    async fn get_health(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetHealthRequest>,
    ) -> ServiceResult<pb::GetHealthResponse> {
        let (t, now) = (admin(&ctx)?.tenant, crate::now());
        let mut items = self.0.shared(now).await.map_err(to_connect)?;
        items.extend(self.0.of(t, now).await.map_err(to_connect)?);
        Response::ok(pb::GetHealthResponse {
            items: items.into_iter().map(item).collect(),
            version: crate::VERSION.to_owned(),
            instances: self.0.instances().into_iter().map(instance).collect(),
            ..Default::default()
        })
    }
}
