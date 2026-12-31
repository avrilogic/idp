//! Serves NotificationService, and ChannelService, over which programs are
//! asked for the same.

use std::sync::Arc;

use connectrpc::{ConnectError, InboundStream, RequestContext, Response};
use connectrpc::{ServiceRequest, ServiceResult, ServiceStream};
use futures_util::{StreamExt, stream};
use idp_api::v1 as pb;
use idp_core::kernel::{Kind as Refusal, refusal};
use idp_core::notification::{Answer, Ask, InPrograms, Program, ProgramWay, ProgramWays};
use idp_core::notification::{Entry, Filter, Kind, Mail, Preset, Service, Waiting, Way, Ways};
use tokio::sync::mpsc;

use crate::channel::{Channels, MAX_SAYS, Question, Said, Says};
use crate::rpcx::{actor, id, ids, origin, time, to_connect};

pub struct Handler {
    pub service: Arc<Service>,
    pub programs: Arc<InPrograms>,
}

/// Where programs open their channels.
pub struct Door(pub Channels);

fn write_kind(kind: Kind) -> pb::NotificationKind {
    use pb::NotificationKind as K;
    match kind {
        Kind::Account => K::NOTIFICATION_KIND_ACCOUNT,
        Kind::SignIn => K::NOTIFICATION_KIND_SIGN_IN,
        Kind::Machine => K::NOTIFICATION_KIND_MACHINE,
        Kind::Keys => K::NOTIFICATION_KIND_KEYS,
        Kind::Asks => K::NOTIFICATION_KIND_ASKS,
        Kind::Answers => K::NOTIFICATION_KIND_ANSWERS,
        Kind::Stands => K::NOTIFICATION_KIND_STANDS,
        Kind::Writes => K::NOTIFICATION_KIND_WRITES,
    }
}

fn write_mail(mail: Mail) -> pb::MailWay {
    match mail {
        Mail::AtOnce => pb::MailWay::MAIL_WAY_AT_ONCE,
        Mail::Daily => pb::MailWay::MAIL_WAY_DAILY,
        Mail::Never => pb::MailWay::MAIL_WAY_NEVER,
    }
}

fn read_mail(mail: Option<pb::MailWay>) -> Option<Mail> {
    match mail? {
        pb::MailWay::MAIL_WAY_AT_ONCE => Some(Mail::AtOnce),
        pb::MailWay::MAIL_WAY_DAILY => Some(Mail::Daily),
        pb::MailWay::MAIL_WAY_NEVER => Some(Mail::Never),
        pb::MailWay::MAIL_WAY_UNSPECIFIED => None,
    }
}

fn read_preset(preset: Option<pb::WaysPreset>) -> Option<Preset> {
    match preset? {
        pb::WaysPreset::WAYS_PRESET_QUIET => Some(Preset::Quiet),
        pb::WaysPreset::WAYS_PRESET_ALL => Some(Preset::All),
        pb::WaysPreset::WAYS_PRESET_OWN => Some(Preset::Own),
        pb::WaysPreset::WAYS_PRESET_UNSPECIFIED => None,
    }
}

fn write_preset(preset: Preset) -> pb::WaysPreset {
    match preset {
        Preset::Quiet => pb::WaysPreset::WAYS_PRESET_QUIET,
        Preset::All => pb::WaysPreset::WAYS_PRESET_ALL,
        Preset::Own => pb::WaysPreset::WAYS_PRESET_OWN,
    }
}

fn write_ways(ways: &Ways) -> (pb::WaysPreset, Vec<pb::Way>) {
    let free = Kind::ALL.into_iter().filter(|k| k.is_free());
    let way = |kind: Kind| {
        let way = ways.way(kind);
        pb::Way {
            kind: write_kind(kind).into(),
            administration: kind.for_admins(),
            listed: way.listed,
            mail: write_mail(way.mail).into(),
            mails: kind.mails().iter().map(|m| write_mail(*m).into()).collect(),
            address_id: way.address.map(|a| a.to_string()).unwrap_or_default(),
            ..Default::default()
        }
    };
    (write_preset(ways.preset()), free.map(way).collect())
}

fn write_entry(e: &Entry) -> pb::Notification {
    pb::Notification {
        id: e.id.to_string(),
        kind: write_kind(e.kind).into(),
        title: e.title.clone(),
        text: e.text.clone(),
        target: e.target.clone(),
        at: time(e.at).into(),
        read: e.read_at.is_some(),
        ..Default::default()
    }
}

fn write_waiting(w: &Waiting) -> pb::Notification {
    pb::Notification {
        id: w.id.to_string(),
        kind: write_kind(w.kind).into(),
        title: w.title.clone(),
        text: w.text.clone(),
        target: w.target.clone(),
        at: time(w.at).into(),
        ..Default::default()
    }
}

fn unknown(what: &str) -> ConnectError {
    to_connect(refusal(
        Refusal::Invalid,
        format!("there is no such {what}"),
    ))
}

fn write_program((p, there): &(Program, bool)) -> pb::OwnProgram {
    pb::OwnProgram {
        id: p.id.clone(),
        name: p.name.clone(),
        icon: p.icon.clone(),
        can_be_asked: p.can_be_asked,
        there: *there,
        takes_address: p.takes_address,
        address_id: p.address.map(|a| a.to_string()).unwrap_or_default(),
        ..Default::default()
    }
}

fn write_program_ways(ways: ProgramWays) -> pb::ProgramWays {
    let way = |w: ProgramWay| pb::ProgramWay {
        kind: w.kind,
        name: w.name,
        text: w.text,
        heading: w.heading,
        listed: w.listed,
        mail: write_mail(w.mail).into(),
        mails: w.mails.iter().map(|m| write_mail(*m).into()).collect(),
        push: w.push,
        ..Default::default()
    };
    pb::ProgramWays {
        preset: write_preset(ways.preset).into(),
        ways: ways.ways.into_iter().map(way).collect(),
        always: ways.always,
        without_mail: ways.without_mail,
        page: ways.page,
        with_push: ways.devices.is_some(),
        devices: ways.devices.unwrap_or_default(),
        ..Default::default()
    }
}

fn read_program_ways(ways: pb::ProgramWays) -> ProgramWays {
    let way = |w: pb::ProgramWay| {
        let mails = w.mails.iter().filter_map(|m| read_mail(m.as_known()));
        Some(ProgramWay {
            mails: mails.collect(),
            mail: read_mail(w.mail.as_known())?,
            kind: w.kind,
            name: w.name,
            text: w.text,
            heading: w.heading,
            listed: w.listed,
            push: w.push,
        })
    };
    ProgramWays {
        preset: read_preset(ways.preset.as_known()).unwrap_or(Preset::Own),
        ways: ways.ways.into_iter().filter_map(way).collect(),
        always: ways.always,
        without_mail: ways.without_mail,
        page: ways.page,
        devices: ways.with_push.then_some(ways.devices),
    }
}

fn read_said(said: pb::OpenRequest) -> Said {
    use pb::__buffa::oneof::{answer::What as Whether, open_request::What};
    use pb::RefusalCode as Code;
    match said.what {
        Some(What::Hello(hello)) => {
            let asked = pb::Subject::SUBJECT_NOTIFICATIONS;
            let mut all = hello.subjects.iter();
            Said::Hello {
                notifications: all.any(|s| s.as_known() == Some(asked)),
            }
        }
        Some(What::Answer(answer)) => {
            let what = match answer.what {
                Some(Whether::Ways(ways)) => Answer::Ways(read_program_ways(*ways)),
                Some(Whether::Refusal(no)) => match no.code.as_known() {
                    Some(Code::REFUSAL_CODE_NO_ACCOUNT) => Answer::NoAccount,
                    Some(Code::REFUSAL_CODE_NOT_ALLOWED) => Answer::NotAllowed(no.text),
                    _ => Answer::Away,
                },
                None => Answer::Away,
            };
            Said::Answer(answer.number, what)
        }
        Some(What::Beat(_)) => Said::Beat,
        None => Said::Else,
    }
}

fn write_question(q: Question) -> pb::Question {
    use pb::__buffa::oneof::question::Ask as Asks;
    let ask: Asks = match q.ask {
        Ask::Ways => pb::AskWays::default().into(),
        Ask::Preset(preset) => pb::AskPreset {
            preset: write_preset(preset).into(),
            ..Default::default()
        }
        .into(),
        Ask::Way { kind, listed, mail } => pb::AskWay {
            kind,
            listed,
            mail: write_mail(mail).into(),
            ..Default::default()
        }
        .into(),
        Ask::Push { kind, push } => pb::AskPush {
            kind,
            push,
            ..Default::default()
        }
        .into(),
    };
    pb::Question {
        number: q.number,
        account: q.account.to_string(),
        language: q.language.unwrap_or_default(),
        ask: Some(ask),
        ..Default::default()
    }
}

fn write_says(says: Says) -> pb::OpenResponse {
    use pb::__buffa::oneof::open_response::What;
    let what: What = match says {
        Says::Welcome => pb::Welcome::default().into(),
        Says::Question(question) => write_question(question).into(),
        Says::Beat => pb::Beat::default().into(),
    };
    pb::OpenResponse {
        what: Some(what),
        ..Default::default()
    }
}

impl pb::ChannelService for Door {
    async fn open(
        &self,
        ctx: RequestContext,
        requests: InboundStream<pb::OpenRequest>,
    ) -> ServiceResult<ServiceStream<pb::OpenResponse>> {
        let caller = self.0.caller(ctx.extensions(), ctx.headers()).await;
        let caller = caller.map_err(to_connect)?;
        let said = requests.map(|m| m.map(|m| read_said(m.to_owned_message())));
        let (says, mut all) = mpsc::channel(MAX_SAYS);
        tokio::spawn(self.0.clone().keep(caller, said, says));
        let all = stream::poll_fn(move |cx| all.poll_recv(cx));
        Response::stream_ok(all.map(|m| m.map(write_says).map_err(to_connect)))
    }
}

impl Handler {
    async fn ask(
        &self,
        ctx: &RequestContext,
        program: &str,
        ask: Ask,
    ) -> Result<(Program, ProgramWays), ConnectError> {
        let done = self.programs.ask(actor(ctx)?, origin(ctx)?, program, &ask);
        done.await.map_err(to_connect)
    }
}

impl pb::NotificationService for Handler {
    async fn look_at_bell(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::LookAtBellRequest>,
    ) -> ServiceResult<pb::LookAtBellResponse> {
        let count = self.service.count(actor(&ctx)?).await;
        Response::ok(pb::LookAtBellResponse {
            count: count.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn list_notifications(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ListNotificationsRequest>,
    ) -> ServiceResult<pb::ListNotificationsResponse> {
        let who = actor(&ctx)?;
        let filter = Filter {
            only_new: r.only_new,
            administration: r.administration,
        };
        let before = match r.before {
            "" => None,
            before => Some(id(before)?),
        };
        let found = self.service.entries(who, filter, before).await;
        let (entries, more) = found.map_err(to_connect)?;
        let waiting = match before {
            None => self.service.waiting(who).await.map_err(to_connect)?,
            Some(_) => vec![],
        };
        Response::ok(pb::ListNotificationsResponse {
            waiting: waiting.iter().map(write_waiting).collect(),
            entries: entries.iter().map(write_entry).collect(),
            more,
            count: self.service.count(who).await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn mark_read(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::MarkReadRequest>,
    ) -> ServiceResult<pb::MarkReadResponse> {
        let who = actor(&ctx)?;
        let which = ids(r.ids.iter().copied())?;
        if !which.is_empty() {
            self.service
                .mark_read(who, &which)
                .await
                .map_err(to_connect)?;
        }
        if !r.until.is_empty() {
            let done = self.service.mark_read_until(who, id(r.until)?).await;
            done.map_err(to_connect)?;
        }
        Response::ok(pb::MarkReadResponse {
            count: self.service.count(who).await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn get_ways(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetWaysRequest>,
    ) -> ServiceResult<pb::GetWaysResponse> {
        let ways = self.service.ways(actor(&ctx)?).await.map_err(to_connect)?;
        let (preset, ways) = write_ways(&ways);
        Response::ok(pb::GetWaysResponse {
            preset: preset.into(),
            ways,
            ..Default::default()
        })
    }

    async fn choose_preset(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChoosePresetRequest>,
    ) -> ServiceResult<pb::ChoosePresetResponse> {
        let preset = read_preset(r.preset.as_known()).ok_or_else(|| unknown("preset"))?;
        let done = self
            .service
            .choose_preset(actor(&ctx)?, origin(&ctx)?, preset);
        let (preset, ways) = write_ways(&done.await.map_err(to_connect)?);
        Response::ok(pb::ChoosePresetResponse {
            preset: preset.into(),
            ways,
            ..Default::default()
        })
    }

    async fn choose_way(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChooseWayRequest>,
    ) -> ServiceResult<pb::ChooseWayResponse> {
        let wanted = r.kind.as_known();
        let kind = Kind::ALL
            .into_iter()
            .find(|k| Some(write_kind(*k)) == wanted);
        let way = Way {
            listed: r.listed,
            mail: read_mail(r.mail.as_known()).ok_or_else(|| unknown("way"))?,
            address: match r.address_id {
                "" => None,
                address => Some(id(address)?),
            },
        };
        let kind = kind.ok_or_else(|| unknown("kind"))?;
        let done = self.service.choose(actor(&ctx)?, origin(&ctx)?, kind, way);
        let (preset, ways) = write_ways(&done.await.map_err(to_connect)?);
        Response::ok(pb::ChooseWayResponse {
            preset: preset.into(),
            ways,
            ..Default::default()
        })
    }

    async fn list_own_programs(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListOwnProgramsRequest>,
    ) -> ServiceResult<pb::ListOwnProgramsResponse> {
        let all = self.programs.all(actor(&ctx)?).await.map_err(to_connect)?;
        Response::ok(pb::ListOwnProgramsResponse {
            programs: all.iter().map(write_program).collect(),
            ..Default::default()
        })
    }

    async fn get_program_ways(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GetProgramWaysRequest>,
    ) -> ServiceResult<pb::GetProgramWaysResponse> {
        let (program, ways) = self.ask(&ctx, r.program_id, Ask::Ways).await?;
        let home = program.home.filter(|_| !ways.page.is_empty());
        Response::ok(pb::GetProgramWaysResponse {
            link: home.map_or(String::new(), |home| format!("{home}{}", ways.page)),
            ways: write_program_ways(ways).into(),
            ..Default::default()
        })
    }

    async fn choose_program_preset(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChooseProgramPresetRequest>,
    ) -> ServiceResult<pb::ChooseProgramPresetResponse> {
        let preset = read_preset(r.preset.as_known()).ok_or_else(|| unknown("preset"))?;
        let done = self.ask(&ctx, r.program_id, Ask::Preset(preset));
        Response::ok(pb::ChooseProgramPresetResponse {
            ways: write_program_ways(done.await?.1).into(),
            ..Default::default()
        })
    }

    async fn choose_program_way(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChooseProgramWayRequest>,
    ) -> ServiceResult<pb::ChooseProgramWayResponse> {
        let ask = Ask::Way {
            kind: r.kind.to_owned(),
            listed: r.listed,
            mail: read_mail(r.mail.as_known()).ok_or_else(|| unknown("way"))?,
        };
        let (_, ways) = self.ask(&ctx, r.program_id, ask).await?;
        Response::ok(pb::ChooseProgramWayResponse {
            ways: write_program_ways(ways).into(),
            ..Default::default()
        })
    }

    async fn choose_program_push(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChooseProgramPushRequest>,
    ) -> ServiceResult<pb::ChooseProgramPushResponse> {
        let ask = Ask::Push {
            kind: r.kind.to_owned(),
            push: r.push,
        };
        let (_, ways) = self.ask(&ctx, r.program_id, ask).await?;
        Response::ok(pb::ChooseProgramPushResponse {
            ways: write_program_ways(ways).into(),
            ..Default::default()
        })
    }
}
