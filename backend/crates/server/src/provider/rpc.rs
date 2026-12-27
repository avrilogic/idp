//! Serves ProgramService, what administrators do with programs, PairingService,
//! how a program connects itself, and VisitService, where somebody is signed in.

use std::sync::Arc;

use connectrpc::{ConnectError, RequestContext, Response, ServiceRequest, ServiceResult};
use http::HeaderMap;
use idp_api::v1 as pb;
use idp_core::kernel::{Algorithm, Duration, Kind, refusal};
use idp_core::provider::{
    Access, Asking, Client, New, NewPairing, Pairing, PairingState, Proof, Service, Settings, Site,
    Visit, Visitor,
};

use crate::now;
use crate::pairing::{Lines, with_key};
use crate::rpcx::{actor, admin, id, ids, origin, time, to_connect};

/// Reads the token that says which browser it is; that cookie is not ours.
pub type Browser = Box<dyn Fn(&HeaderMap) -> Option<String> + Send + Sync>;

pub struct Handler {
    pub service: Arc<Service>,
    pub lines: Lines,
    pub browser: Browser,
}

fn program(c: &Client) -> pb::Program {
    let c = c.data();
    pb::Program {
        id: c.id.clone(),
        settings: pb::Settings {
            name: c.name.clone(),
            icon: c.icon.clone(),
            redirects: c.redirects.clone(),
            after_logout: c.after_logout.clone(),
            backchannel_logout: c.backchannel_logout.clone().unwrap_or_default(),
            rs256: c.algorithm == Algorithm::Rs256,
            pkce_optional: c.pkce_optional,
            may_type: c.may_type,
            may_move: c.may_move,
            ..Default::default()
        }
        .into(),
        proof: match c.proof {
            Proof::Secret => pb::Proof::PROOF_SECRET,
            Proof::Key => pb::Proof::PROOF_KEY,
            Proof::Nothing => pb::Proof::PROOF_NOTHING,
        }
        .into(),
        access: pb::Access {
            everybody: c.everybody,
            people_ids: c.allowed.iter().map(ToString::to_string).collect(),
            group_ids: c.groups.iter().map(ToString::to_string).collect(),
            ..Default::default()
        }
        .into(),
        created_at: time(c.created_at).into(),
        secrets: c.secrets.iter().map(|s| time(s.created_at)).collect(),
        version: c.version,
        connection: c
            .connected_at
            .map(|at| pb::Connection {
                connected_at: time(at).into(),
                proved_at: c.proved_at.map(time).into(),
                software: c.software.id.clone(),
                software_version: c.software.version.clone(),
                accounts: c.software.accounts.clone(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    }
}

fn pairing(p: &Pairing) -> pb::Pairing {
    let d = p.data();
    let (state, by) = match &d.state {
        PairingState::Used(_, by) => (pb::PairingState::PAIRING_STATE_USED, by.clone()),
        PairingState::Withdrawn(_) => (pb::PairingState::PAIRING_STATE_WITHDRAWN, String::new()),
        PairingState::Open if p.is_open(now()) => {
            (pb::PairingState::PAIRING_STATE_OPEN, String::new())
        }
        PairingState::Open => (pb::PairingState::PAIRING_STATE_OVER, String::new()),
    };
    pb::Pairing {
        id: d.id.to_string(),
        name: d.name.clone(),
        host: d.host.clone(),
        renews: d.renews.clone().unwrap_or_default(),
        made_at: time(d.made_at).into(),
        ends_at: time(d.ends_at).into(),
        state: state.into(),
        program_id: by,
        refused_at: d.refused_at.map(time).into(),
        ..Default::default()
    }
}

fn asking(a: &Asking) -> pb::Asking {
    let d = a.data();
    pb::Asking {
        id: d.id.to_string(),
        name: a.name().to_owned(),
        host: d.host.clone(),
        redirects: d.told.redirects.clone(),
        software: d.told.software.id.clone(),
        software_version: d.told.software.version.clone(),
        from: d.from.clone(),
        asked_at: time(d.asked_at).into(),
        ends_at: time(d.ends_at).into(),
        ..Default::default()
    }
}

fn settings(s: &pb::__buffa::view::SettingsView<'_>) -> Settings {
    let texts = |all: &[&str]| all.iter().map(|a| (*a).to_owned()).collect();
    Settings {
        name: s.name.to_owned(),
        icon: s.icon.to_owned(),
        redirects: texts(&s.redirects),
        after_logout: texts(&s.after_logout),
        backchannel_logout: Some(s.backchannel_logout.trim().to_owned()).filter(|a| !a.is_empty()),
        algorithm: match s.rs256 {
            true => Algorithm::Rs256,
            false => Algorithm::Es256,
        },
        pkce_optional: s.pkce_optional,
        may_type: s.may_type,
        may_move: s.may_move,
    }
}

fn key(text: &str) -> Option<&str> {
    Some(text).filter(|k| !k.trim().is_empty())
}

impl pb::ProgramService for Handler {
    async fn list_programs(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListProgramsRequest>,
    ) -> ServiceResult<pb::ListProgramsResponse> {
        let all = self.service.programs(admin(&ctx)?.tenant).await;
        Response::ok(pb::ListProgramsResponse {
            programs: all.map_err(to_connect)?.iter().map(program).collect(),
            ..Default::default()
        })
    }

    async fn get_program(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GetProgramRequest>,
    ) -> ServiceResult<pb::GetProgramResponse> {
        let t = admin(&ctx)?.tenant;
        let found = self.service.program(t, r.id).await.map_err(to_connect)?;
        let there = self.service.connected(t, r.id).await;
        let (connected, kept_there) = there.map_err(to_connect)?;
        Response::ok(pb::GetProgramResponse {
            program: program(&found).into(),
            connected,
            kept_there,
            ..Default::default()
        })
    }

    async fn add_program(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddProgramRequest>,
    ) -> ServiceResult<pb::AddProgramResponse> {
        let by = admin(&ctx)?;
        let new = New {
            id: r.id.to_owned(),
            settings: settings(&r.settings),
            proof: match r.proof.as_known() {
                Some(pb::Proof::PROOF_SECRET) => Proof::Secret,
                Some(pb::Proof::PROOF_KEY) => Proof::Key,
                Some(pb::Proof::PROOF_NOTHING) => Proof::Nothing,
                _ => {
                    let text = "say how the program proves itself";
                    return Err(to_connect(refusal(Kind::Invalid, text)));
                }
            },
            everybody: false,
        };
        let added = self
            .service
            .create(by.tenant, &by.origin(), new, key(r.key))
            .await;
        Response::ok(pb::AddProgramResponse {
            secret: added.map_err(to_connect)?.1.unwrap_or_default(),
            ..Default::default()
        })
    }

    async fn change_program(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChangeProgramRequest>,
    ) -> ServiceResult<pb::ChangeProgramResponse> {
        let (by, read) = (admin(&ctx)?, (r.id, r.version));
        let done = self
            .service
            .change(by.tenant, &by.origin(), read, settings(&r.settings))
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::ChangeProgramResponse::default())
    }

    async fn set_access(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetAccessRequest>,
    ) -> ServiceResult<pb::SetAccessResponse> {
        let (by, read) = (admin(&ctx)?, (r.id, r.version));
        let access = Access {
            everybody: r.access.everybody,
            people: ids(r.access.people_ids.iter().copied())?,
            groups: ids(r.access.group_ids.iter().copied())?,
        };
        let done = self
            .service
            .set_access(by.tenant, &by.origin(), read, access)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetAccessResponse::default())
    }

    async fn new_secret(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::NewSecretRequest>,
    ) -> ServiceResult<pb::NewSecretResponse> {
        let by = admin(&ctx)?;
        let secret = self
            .service
            .add_secret(by.tenant, &by.origin(), r.id, key(r.key))
            .await;
        Response::ok(pb::NewSecretResponse {
            secret: secret.map_err(to_connect)?.unwrap_or_default(),
            ..Default::default()
        })
    }

    async fn remove_program(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveProgramRequest>,
    ) -> ServiceResult<pb::RemoveProgramResponse> {
        let by = admin(&ctx)?;
        let done = self.service.remove(by.tenant, &by.origin(), r.id).await;
        done.map_err(to_connect)?;
        Response::ok(pb::RemoveProgramResponse::default())
    }
}

impl pb::PairingService for Handler {
    async fn new_key(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::NewKeyRequest>,
    ) -> ServiceResult<pb::NewKeyResponse> {
        let by = admin(&ctx)?;
        // First of all: without a line no key shall be left open.
        let line = self.lines.line(by.tenant).await.map_err(to_connect)?;
        let new = NewPairing {
            name: r.name.to_owned(),
            host: r.host.to_owned(),
            renews: Some(r.renews.to_owned()).filter(|id| !id.is_empty()),
            length: Duration::minutes(r.minutes.into()),
        };
        let made = self.service.new_pairing(by.tenant, &by.origin(), new).await;
        let (made, key) = made.map_err(to_connect)?;
        Response::ok(pb::NewKeyResponse {
            line: with_key(&line, &key),
            pairing: pairing(&made).into(),
            ..Default::default()
        })
    }

    async fn get_pairing(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GetPairingRequest>,
    ) -> ServiceResult<pb::GetPairingResponse> {
        let found = self.service.pairing(admin(&ctx)?.tenant, id(r.id)?).await;
        Response::ok(pb::GetPairingResponse {
            pairing: pairing(&found.map_err(to_connect)?).into(),
            ..Default::default()
        })
    }

    async fn list_pairings(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListPairingsRequest>,
    ) -> ServiceResult<pb::ListPairingsResponse> {
        let t = admin(&ctx)?.tenant;
        let open = self.service.open_pairings(t).await.map_err(to_connect)?;
        let waiting = self.service.waiting_programs(t).await;
        let waiting = waiting.map_err(to_connect)?;
        let line = self.lines.for_asking(t).await.map_err(to_connect)?;
        Response::ok(pb::ListPairingsResponse {
            pairings: open.iter().map(pairing).collect(),
            possible: self.lines.are_possible(t).await.map_err(to_connect)?,
            askings: waiting.iter().map(asking).collect(),
            asking_line: line.unwrap_or_default(),
            ..Default::default()
        })
    }

    async fn look_at_code(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::LookAtCodeRequest>,
    ) -> ServiceResult<pb::LookAtCodeResponse> {
        let found = self.service.look_at_code(admin(&ctx)?.tenant, r.code).await;
        let (found, there) = found.map_err(to_connect)?;
        Response::ok(pb::LookAtCodeResponse {
            asking: asking(&found).into(),
            program_ids: there.iter().map(|c| c.data().id.clone()).collect(),
            ..Default::default()
        })
    }

    async fn approve(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ApproveRequest>,
    ) -> ServiceResult<pb::ApproveResponse> {
        let by = admin(&ctx)?;
        let renews = Some(r.renews).filter(|id| !id.is_empty());
        let origin = by.origin();
        let done = self
            .service
            .approve(by.tenant, &origin, r.code, r.name, renews);
        let client = done.await.map_err(to_connect)?;
        Response::ok(pb::ApproveResponse {
            program_id: client.data().id.clone(),
            ..Default::default()
        })
    }

    async fn refuse(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RefuseRequest>,
    ) -> ServiceResult<pb::RefuseResponse> {
        let (by, id) = (admin(&ctx)?, id(r.id)?);
        let done = self.service.refuse(by.tenant, &by.origin(), id).await;
        done.map_err(to_connect)?;
        Response::ok(pb::RefuseResponse::default())
    }

    async fn withdraw(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::WithdrawRequest>,
    ) -> ServiceResult<pb::WithdrawResponse> {
        let (by, id) = (admin(&ctx)?, id(r.id)?);
        let done = self
            .service
            .withdraw_pairing(by.tenant, &by.origin(), id)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::WithdrawResponse::default())
    }
}

impl pb::VisitService for Handler {
    async fn look_at_request(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::LookAtRequestRequest>,
    ) -> ServiceResult<pb::LookAtRequestResponse> {
        let site = ctx.extensions().get::<Site>().ok_or_else(|| {
            tracing::error!("a call without a site");
            ConnectError::internal("internal error")
        })?;
        let found = match (self.browser)(ctx.headers()) {
            Some(browser) => {
                let who = Visitor {
                    browser,
                    address: String::new(),
                    login: None,
                };
                self.service.waits(site, &who, r.request).await
            }
            None => Ok(None),
        };
        let found = found.map_err(to_connect)?.ok_or_else(|| {
            let text = "no program waits for this browser";
            to_connect(refusal(Kind::NotFound, text))
        })?;
        Response::ok(pb::LookAtRequestResponse {
            program_id: found.client.data().id.clone(),
            program_name: found.client.data().name.clone(),
            program_icon: found.client.data().icon.clone(),
            email: found.address().to_owned(),
            ..Default::default()
        })
    }

    async fn list_visits(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListVisitsRequest>,
    ) -> ServiceResult<pb::ListVisitsResponse> {
        let me = actor(&ctx)?;
        let all = self
            .service
            .visits(me.tenant, me.id)
            .await
            .map_err(to_connect)?;
        let visit = |v: Visit| pb::Visit {
            session_id: v.session.to_string(),
            program_id: v.client,
            program_name: v.name,
            program_icon: v.icon,
            signed_in_at: time(v.at).into(),
            ..Default::default()
        };
        let unheard = self.service.unheard(me.tenant, me.id).await;
        let unheard = unheard.map_err(to_connect)?.into_iter();
        let unheard = unheard.map(|(program_name, since)| pb::Unheard {
            program_name,
            silent_since: since.map(time).into(),
            ..Default::default()
        });
        Response::ok(pb::ListVisitsResponse {
            visits: all.into_iter().map(visit).collect(),
            unheard: unheard.collect(),
            ..Default::default()
        })
    }

    async fn end_visit(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::EndVisitRequest>,
    ) -> ServiceResult<pb::EndVisitResponse> {
        let (me, session) = (actor(&ctx)?, id(r.session_id)?);
        let visit = (session, r.program_id);
        let done = self
            .service
            .end_visit(me.tenant, origin(&ctx)?, me.id, visit);
        let done = done.await;
        done.map_err(to_connect)?;
        Response::ok(pb::EndVisitResponse::default())
    }
}
