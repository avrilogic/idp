//! Serves MailService: whether mail works, for administrators.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::kernel::{Error, Kind, refusal};
use idp_core::mail::{Mail, Service};

use crate::rpcx::{admin, to_connect};

pub struct Handler {
    pub service: Arc<Service>,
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
        admin(&ctx)?;
        let mail = Mail {
            to: r.to.to_owned(),
            subject: "Test mail".to_owned(),
            text: "This mail shows that mail works.\n".to_owned(),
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
