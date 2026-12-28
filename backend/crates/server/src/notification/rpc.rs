//! Serves NotificationService.

use std::sync::Arc;

use connectrpc::{ConnectError, RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::kernel::{Kind as Refusal, refusal};
use idp_core::notification::{Entry, Filter, Kind, Mail, Preset, Service, Waiting, Way, Ways};

use crate::rpcx::{actor, id, ids, origin, time, to_connect};

pub struct Handler(pub Arc<Service>);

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

impl pb::NotificationService for Handler {
    async fn look_at_bell(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::LookAtBellRequest>,
    ) -> ServiceResult<pb::LookAtBellResponse> {
        let count = self.0.count(actor(&ctx)?).await;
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
        let found = self.0.entries(who, filter, before).await;
        let (entries, more) = found.map_err(to_connect)?;
        let waiting = match before {
            None => self.0.waiting(who).await.map_err(to_connect)?,
            Some(_) => vec![],
        };
        Response::ok(pb::ListNotificationsResponse {
            waiting: waiting.iter().map(write_waiting).collect(),
            entries: entries.iter().map(write_entry).collect(),
            more,
            count: self.0.count(who).await.map_err(to_connect)?,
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
            self.0.mark_read(who, &which).await.map_err(to_connect)?;
        }
        if !r.until.is_empty() {
            let done = self.0.mark_read_until(who, id(r.until)?).await;
            done.map_err(to_connect)?;
        }
        Response::ok(pb::MarkReadResponse {
            count: self.0.count(who).await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn get_ways(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetWaysRequest>,
    ) -> ServiceResult<pb::GetWaysResponse> {
        let ways = self.0.ways(actor(&ctx)?).await.map_err(to_connect)?;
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
        let preset = match r.preset.as_known() {
            Some(pb::WaysPreset::WAYS_PRESET_QUIET) => Preset::Quiet,
            Some(pb::WaysPreset::WAYS_PRESET_ALL) => Preset::All,
            Some(pb::WaysPreset::WAYS_PRESET_OWN) => Preset::Own,
            _ => return Err(unknown("preset")),
        };
        let done = self.0.choose_preset(actor(&ctx)?, origin(&ctx)?, preset);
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
        let mail = match r.mail.as_known() {
            Some(pb::MailWay::MAIL_WAY_AT_ONCE) => Mail::AtOnce,
            Some(pb::MailWay::MAIL_WAY_DAILY) => Mail::Daily,
            Some(pb::MailWay::MAIL_WAY_NEVER) => Mail::Never,
            _ => return Err(unknown("way")),
        };
        let way = Way {
            listed: r.listed,
            mail,
            address: match r.address_id {
                "" => None,
                address => Some(id(address)?),
            },
        };
        let kind = kind.ok_or_else(|| unknown("kind"))?;
        let done = self.0.choose(actor(&ctx)?, origin(&ctx)?, kind, way);
        let (preset, ways) = write_ways(&done.await.map_err(to_connect)?);
        Response::ok(pb::ChooseWayResponse {
            preset: preset.into(),
            ways,
            ..Default::default()
        })
    }
}
