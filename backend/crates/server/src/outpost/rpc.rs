//! Serves OutpostService: what administrators do with outposts and their hosts.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::outpost::{Free, Headers, Host, Outpost, Service, Settings};

use crate::now;
use crate::pairing::{Lines, with_key};
use crate::rpcx::{admin, id, time, to_connect};

pub struct Handler {
    pub service: Arc<Service>,
    pub lines: Lines,
}

fn host(h: &Host) -> pb::GuardedHost {
    pb::GuardedHost {
        program_id: h.program.clone(),
        name: h.name.clone(),
        host: h.host.clone(),
        guarding: pb::Guarding {
            free_paths: h.free.iter().map(|f| Free::text(f).to_owned()).collect(),
            user_header: h.headers.user.clone(),
            name_header: h.headers.name.clone(),
            email_header: h.headers.email.clone(),
            groups_header: h.headers.groups.clone(),
            sensitive: h.sensitive,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn outpost(o: &Outpost) -> pb::Outpost {
    let d = o.data();
    let line = d.line.as_ref().filter(|_| o.is_open(now()));
    pb::Outpost {
        id: d.id.to_string(),
        name: d.name.clone(),
        made_at: time(d.made_at).into(),
        line_ends_at: line.map(|l| time(l.ends_at)).into(),
        joined_at: d.joined.as_ref().map(|j| time(j.at)).into(),
        asked_at: d.asked_at.map(time).into(),
        software_version: d.software.clone(),
        hosts: d.hosts.iter().map(host).collect(),
        version: d.version,
        ..Default::default()
    }
}

fn settings(g: &pb::__buffa::view::GuardingView<'_>) -> Settings {
    Settings {
        free: g.free_paths.iter().map(|f| (*f).to_owned()).collect(),
        headers: Headers {
            user: g.user_header.to_owned(),
            name: g.name_header.to_owned(),
            email: g.email_header.to_owned(),
            groups: g.groups_header.to_owned(),
        },
        sensitive: g.sensitive,
    }
}

impl pb::OutpostService for Handler {
    async fn list_outposts(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListOutpostsRequest>,
    ) -> ServiceResult<pb::ListOutpostsResponse> {
        let t = admin(&ctx)?.tenant;
        let all = self.service.outposts(t).await.map_err(to_connect)?;
        Response::ok(pb::ListOutpostsResponse {
            outposts: all.iter().map(outpost).collect(),
            possible: self.lines.are_possible(t).await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn add_outpost(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddOutpostRequest>,
    ) -> ServiceResult<pb::AddOutpostResponse> {
        let by = admin(&ctx)?;
        // First: without an address to join at there is no line.
        let line = self.lines.line(by.tenant).await.map_err(to_connect)?;
        let added = self.service.add(by.tenant, &by.origin(), r.name).await;
        let (added, key) = added.map_err(to_connect)?;
        Response::ok(pb::AddOutpostResponse {
            line: with_key(&line, &key),
            id: added.data().id.to_string(),
            ..Default::default()
        })
    }

    async fn new_line(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::NewLineRequest>,
    ) -> ServiceResult<pb::NewLineResponse> {
        let by = admin(&ctx)?;
        let line = self.lines.line(by.tenant).await.map_err(to_connect)?;
        let made = self
            .service
            .new_line(by.tenant, &by.origin(), id(r.id)?)
            .await;
        let (_, key) = made.map_err(to_connect)?;
        Response::ok(pb::NewLineResponse {
            line: with_key(&line, &key),
            ..Default::default()
        })
    }

    async fn remove_outpost(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveOutpostRequest>,
    ) -> ServiceResult<pb::RemoveOutpostResponse> {
        let by = admin(&ctx)?;
        let done = self
            .service
            .remove(by.tenant, &by.origin(), id(r.id)?)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::RemoveOutpostResponse::default())
    }

    async fn add_host(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddHostRequest>,
    ) -> ServiceResult<pb::AddHostResponse> {
        let by = admin(&ctx)?;
        let (outpost, new) = (id(r.outpost_id)?, settings(&r.guarding));
        let host = (r.name, r.host);
        let guards = self
            .service
            .guard(by.tenant, &by.origin(), outpost, host, new)
            .await;
        Response::ok(pb::AddHostResponse {
            program_id: guards.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn change_host(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChangeHostRequest>,
    ) -> ServiceResult<pb::ChangeHostResponse> {
        let by = admin(&ctx)?;
        let (read, new) = ((id(r.outpost_id)?, r.version), settings(&r.guarding));
        let done = self
            .service
            .change(by.tenant, &by.origin(), read, r.program_id, new)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::ChangeHostResponse::default())
    }

    async fn remove_host(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveHostRequest>,
    ) -> ServiceResult<pb::RemoveHostResponse> {
        let by = admin(&ctx)?;
        let outpost = id(r.outpost_id)?;
        let done = self
            .service
            .leave(by.tenant, &by.origin(), outpost, r.program_id)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::RemoveHostResponse::default())
    }
}
