//! Serves MailService: whether mail works, for administrators.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::kernel::{Error, Kind, TenantId, async_trait, refusal};
use idp_core::mail::{Letter, Mail, Service};

use crate::rpcx::{admin, to_connect};

/// Writes the mail that shows whether mail works. It looks like the others, so
/// whoever sends it sees them as well.
#[async_trait]
pub trait Writer: Send + Sync {
    async fn test_mail(&self, t: TenantId) -> Letter;
}

pub struct Handler {
    pub service: Arc<Service>,
    pub writer: Arc<dyn Writer>,
    /// As it is set in the environment (docu/mail.md).
    pub server: String,
    pub from: String,
}

impl pb::MailService for Handler {
    async fn get_mail_settings(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetMailSettingsRequest>,
    ) -> ServiceResult<pb::GetMailSettingsResponse> {
        admin(&ctx)?;
        Response::ok(pb::GetMailSettingsResponse {
            server: self.server.clone(),
            from: self.from.clone(),
            ..Default::default()
        })
    }

    async fn send_test_mail(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SendTestMailRequest>,
    ) -> ServiceResult<pb::SendTestMailResponse> {
        let t = admin(&ctx)?.tenant;
        let mail = Mail {
            to: r.to.to_owned(),
            letter: self.writer.test_mail(t).await,
        };
        // An administrator may read what the mail server says.
        self.service.send_now(&mail).await.map_err(|e| {
            to_connect(match e {
                Error::Fault(e) => {
                    let text = format!("the mail server did not take it: {e}");
                    refusal(Kind::Precondition, text)
                }
                refusal @ Error::Refusal { .. } => refusal,
            })
        })?;
        Response::ok(pb::SendTestMailResponse::default())
    }
}
