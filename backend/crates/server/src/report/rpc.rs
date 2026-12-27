//! Serves ReportService.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::kernel::{Kind, refusal};
use idp_core::report::{Report, Service, Sort};

use crate::rpcx::{actor, id, to_connect};

pub struct Handler(pub Arc<Service>);

impl pb::ReportService for Handler {
    async fn submit_report(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SubmitReportRequest>,
    ) -> ServiceResult<pb::SubmitReportResponse> {
        let sort = match r.kind.as_known() {
            Some(pb::ReportKind::REPORT_KIND_BUG) => Sort::Bug,
            Some(pb::ReportKind::REPORT_KIND_IDEA) => Sort::Idea,
            Some(pb::ReportKind::REPORT_KIND_QUESTION) => Sort::Question,
            _ => {
                let what = "say what it is: a bug, an idea or a question";
                return Err(to_connect(refusal(Kind::Invalid, what)));
            }
        };
        let report = Report {
            request: id(r.request_id)?,
            sort,
            title: r.title.to_owned(),
            text: r.text.to_owned(),
            page: r.page.to_owned(),
            browser: r.browser.to_owned(),
            picture: r.picture.to_vec(),
        };
        let number = self.0.submit(actor(&ctx)?, report).await;
        Response::ok(pb::SubmitReportResponse {
            number: number.map_err(to_connect)?,
            ..Default::default()
        })
    }
}
