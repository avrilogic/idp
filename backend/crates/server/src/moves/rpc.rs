//! Serves MoveService.

use connectrpc::{ConnectError, RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;

use super::{From, Moves};
use crate::rpcx::{id, to_connect};

fn from(ctx: &RequestContext) -> Result<From<'_>, ConnectError> {
    let without = || {
        tracing::error!("a call without a site");
        ConnectError::internal("internal error")
    };
    let all = ctx.extensions();
    Ok(From {
        site: all.get().ok_or_else(without)?,
        home: all.get().ok_or_else(without)?,
        headers: ctx.headers(),
        peer: ctx.peer_addr().map(|a| a.ip()),
    })
}

impl pb::MoveService for Moves {
    async fn look_at_move(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::LookAtMoveRequest>,
    ) -> ServiceResult<pb::LookAtMoveResponse> {
        let look = self.look(&from(&ctx)?, r.request).await;
        let look = look.map_err(to_connect)?;
        let program = look.waits.client.data();
        let moved = look.moved().unwrap_or_default();
        let (my_email, my_name) = look.me.clone().unwrap_or_default();
        Response::ok(pb::LookAtMoveResponse {
            program_name: program.name.clone(),
            program_icon: program.icon.clone(),
            program_id: program.id.clone(),
            separate: look.moved().is_none(),
            email: moved.email,
            name: moved.name,
            has_password: look.waits.hash.is_some(),
            my_email,
            my_name,
            needs_sign_in: look.waits.needs_sign_in,
            ..Default::default()
        })
    }

    async fn ask_move_code(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskMoveCodeRequest>,
    ) -> ServiceResult<pb::AskMoveCodeResponse> {
        let sent = self.ask_code(&from(&ctx)?, r.request).await;
        Response::ok(pb::AskMoveCodeResponse {
            code_id: sent.map_err(to_connect)?.to_string(),
            ..Default::default()
        })
    }

    async fn move_in(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::MoveInRequest>,
    ) -> ServiceResult<pb::MoveInResponse> {
        let (from, sent) = (from(&ctx)?, (id(r.code_id)?, r.code));
        let done = self.with_password(&from, r.request, sent, (r.name, r.password, r.same));
        Response::ok(pb::MoveInResponse {
            email: done.await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn agree(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AgreeRequest>,
    ) -> ServiceResult<pb::AgreeResponse> {
        let done = Moves::agree(self, &from(&ctx)?, r.request).await;
        done.map_err(to_connect)?;
        Response::ok(pb::AgreeResponse::default())
    }
}
