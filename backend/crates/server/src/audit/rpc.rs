//! Serves LogService.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::audit::{Entry, Search, Service};
use idp_core::kernel::By;

use crate::rpcx::{actor, admin, id, time, to_connect};

pub struct Handler(pub Arc<Service>);

fn entry(e: Entry) -> pb::Entry {
    pb::Entry {
        number: e.number,
        at: time(e.at).into(),
        by: Some(match e.origin.by {
            By::Person(id) => pb::entry::By::Person(id.to_string()),
            By::Command => pb::entry::By::Command(true),
            By::Stranger => pb::entry::By::Stranger(true),
            By::Clockwork => pb::entry::By::Clockwork(true),
        }),
        by_name: e.by_name.unwrap_or_default(),
        address: e.origin.address,
        action: e.action,
        object: e.object,
        object_name: e.object_name.unwrap_or_default(),
        before: e.before.unwrap_or_default(),
        after: e.after.unwrap_or_default(),
        program_name: e.program_name.unwrap_or_default(),
        ..Default::default()
    }
}

/// 0 is none.
fn number(n: i64) -> Option<i64> {
    Some(n).filter(|n| *n > 0)
}

impl pb::LogService for Handler {
    async fn list_entries(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ListEntriesRequest>,
    ) -> ServiceResult<pb::ListEntriesResponse> {
        let search = Search {
            about: match r.account_id {
                "" => None,
                account => Some(id(account)?),
            },
            action: r.action.to_owned(),
            before: number(r.before),
        };
        let found = self.0.entries(admin(&ctx)?.tenant, &search).await;
        let (entries, more) = found.map_err(to_connect)?;
        Response::ok(pb::ListEntriesResponse {
            entries: entries.into_iter().map(entry).collect(),
            more,
            ..Default::default()
        })
    }

    async fn list_own_entries(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ListOwnEntriesRequest>,
    ) -> ServiceResult<pb::ListOwnEntriesResponse> {
        let found = self.0.own(actor(&ctx)?, number(r.before)).await;
        let (entries, more) = found.map_err(to_connect)?;
        Response::ok(pb::ListOwnEntriesResponse {
            entries: entries.into_iter().map(entry).collect(),
            more,
            ..Default::default()
        })
    }
}
