//! Serves AgentService.

use std::sync::Arc;

use buffa_types::google::protobuf::Timestamp;
use connectrpc::{ConnectError, RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::agent::{Action, Key, Level, Limit, Owner, Place, Service, Wanted, Wish};
use idp_core::kernel::{Kind, Result, Time, Uuid, refusal};

use crate::now;
use crate::rpcx::{Stands, actor, admin, id, origin, time, to_connect};

/// Which browser asks, and how this idp is called in an answer to an app.
/// Neither is known here.
pub type Where = Box<dyn Fn(&RequestContext) -> Option<(String, String)> + Send + Sync>;

pub struct Handler {
    pub service: Arc<Service>,
    pub place: Where,
}

type Answer<T> = std::result::Result<T, ConnectError>;

fn owner(ctx: &RequestContext) -> Answer<Owner<'_>> {
    Ok(Owner {
        actor: actor(ctx)?,
        origin: origin(ctx)?,
        proved: ctx.extensions().get::<Stands>().is_some_and(|s| s.proved),
    })
}

fn level(l: Option<Level>) -> pb::Level {
    match l {
        Some(Level::Read) => pb::Level::LEVEL_READ,
        Some(Level::Change) => pb::Level::LEVEL_CHANGE,
        None => pb::Level::LEVEL_UNSPECIFIED,
    }
}

fn read_time(t: Option<&Timestamp>) -> Result<Option<Time>> {
    let read = |t: &Timestamp| Time::from_unix_timestamp(t.seconds);
    let time = t.map(read).transpose();
    time.map_err(|_| refusal(Kind::Invalid, "this is no time"))
}

fn read_limit(l: &pb::KeyLimit) -> Result<Limit> {
    Ok(Limit {
        program: l.program_id.clone(),
        level: match l.level.as_known() {
            Some(pb::Level::LEVEL_READ) => Some(Level::Read),
            Some(pb::Level::LEVEL_CHANGE) => Some(Level::Change),
            Some(pb::Level::LEVEL_UNSPECIFIED) => None,
            // What manages is chosen by name.
            Some(pb::Level::LEVEL_MANAGE) | None => {
                return Err(refusal(Kind::Invalid, "a key has no such level"));
            }
        },
        actions: l.actions.iter().cloned().collect(),
        used_at: None,
    })
}

fn wanted(name: &str, until: Option<&Timestamp>, limits: &[pb::KeyLimit]) -> Answer<Wanted> {
    let read = || {
        Ok(Wanted {
            name: name.to_owned(),
            until: read_time(until)?,
            limits: limits.iter().map(read_limit).collect::<Result<_>>()?,
        })
    };
    read().map_err(to_connect)
}

fn limit(l: &Limit) -> pb::KeyLimit {
    pb::KeyLimit {
        program_id: l.program.clone(),
        level: level(l.level).into(),
        actions: l.actions.iter().cloned().collect(),
        used_at: l.used_at.map(time).into(),
        ..Default::default()
    }
}

fn key(key: &Key) -> pb::Key {
    let (k, now) = (key.data(), now());
    pb::Key {
        id: k.id.to_string(),
        name: k.name.clone(),
        agent: k.agent,
        app: key.app(),
        created_at: time(k.created_at).into(),
        until: k.until.map(time).into(),
        ended: key.is_over(now),
        limits: k.limits.iter().map(limit).collect(),
        old_secret_until: k
            .secrets
            .iter()
            .filter_map(|s| s.until)
            .find(|end| now < *end)
            .map(time)
            .into(),
        version: k.version,
        ..Default::default()
    }
}

fn action(a: &Action) -> pb::KeyAction {
    pb::KeyAction {
        name: a.name.clone(),
        title: a.title.clone(),
        level: match a.level {
            None => pb::Level::LEVEL_MANAGE,
            some => level(some),
        }
        .into(),
        mine: a.mine,
        roles: a.roles.clone(),
        ..Default::default()
    }
}

fn program(p: &Place) -> pb::KeyProgram {
    let actions = p.actions.iter().filter(|a| a.for_keys);
    pb::KeyProgram {
        id: p.id.clone(),
        name: p.name.clone(),
        icon: p.icon.clone(),
        actions: actions.map(action).collect(),
        help: p.help.clone(),
        ..Default::default()
    }
}

fn wish(w: &Wish) -> pb::Wish {
    pb::Wish {
        id: w.id.to_string(),
        key_id: w.key.to_string(),
        program_id: w.program.clone(),
        action: w.action.clone(),
        why: w.why.clone(),
        asked_at: time(w.asked_at).into(),
        ..Default::default()
    }
}

impl Handler {
    /// Which browser it is, and how we are called.
    fn place(&self, ctx: &RequestContext) -> Answer<(String, String)> {
        (self.place)(ctx).ok_or_else(|| {
            let text = "this took too long; begin again in the app";
            to_connect(refusal(Kind::NotFound, text))
        })
    }
}

impl pb::AgentService for Handler {
    async fn list_keys(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListKeysRequest>,
    ) -> ServiceResult<pb::ListKeysResponse> {
        let all = self.service.overview(&owner(&ctx)?).await;
        let all = all.map_err(to_connect)?;
        Response::ok(pb::ListKeysResponse {
            keys: all.keys.iter().map(key).collect(),
            programs: all.places.iter().map(program).collect(),
            wishes: all.wishes.iter().map(wish).collect(),
            ..Default::default()
        })
    }

    async fn make_key(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::MakeKeyRequest>,
    ) -> ServiceResult<pb::MakeKeyResponse> {
        let r = r.to_owned_message();
        let wanted = wanted(&r.name, r.until.as_option(), &r.limits)?;
        let made = self.service.make(&owner(&ctx)?, r.agent, wanted).await;
        Response::ok(pb::MakeKeyResponse {
            key: made.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn change_key(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ChangeKeyRequest>,
    ) -> ServiceResult<pb::ChangeKeyResponse> {
        let r = r.to_owned_message();
        let wanted = wanted(&r.name, r.until.as_option(), &r.limits)?;
        let which = (id(&r.id)?, r.version);
        let done = self.service.change(&owner(&ctx)?, which, wanted).await;
        done.map_err(to_connect)?;
        Response::ok(pb::ChangeKeyResponse::default())
    }

    async fn new_key_secret(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::NewKeySecretRequest>,
    ) -> ServiceResult<pb::NewKeySecretResponse> {
        let which = (id(r.id)?, r.version);
        let made = self.service.renew(&owner(&ctx)?, which, r.keep).await;
        Response::ok(pb::NewKeySecretResponse {
            key: made.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn end_key(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::EndKeyRequest>,
    ) -> ServiceResult<pb::EndKeyResponse> {
        let done = self.service.end(&owner(&ctx)?, id(r.id)?).await;
        done.map_err(to_connect)?;
        Response::ok(pb::EndKeyResponse::default())
    }

    async fn grant_wish(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GrantWishRequest>,
    ) -> ServiceResult<pb::GrantWishResponse> {
        let done = self.service.grant(&owner(&ctx)?, id(r.id)?).await;
        done.map_err(to_connect)?;
        Response::ok(pb::GrantWishResponse::default())
    }

    async fn refuse_wish(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RefuseWishRequest>,
    ) -> ServiceResult<pb::RefuseWishResponse> {
        let done = self.service.refuse_wish(&owner(&ctx)?, id(r.id)?).await;
        done.map_err(to_connect)?;
        Response::ok(pb::RefuseWishResponse::default())
    }

    async fn look_at_app(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::LookAtAppRequest>,
    ) -> ServiceResult<pb::LookAtAppResponse> {
        let (browser, _) = self.place(&ctx)?;
        let look = self.service.look(&owner(&ctx)?, &browser, r.request).await;
        let look = look.map_err(to_connect)?;
        let (place, trouble) = match &look.place {
            Ok(place) => (Some(program(place)), String::new()),
            Err(trouble) => (None, trouble.text.to_owned()),
        };
        Response::ok(pb::LookAtAppResponse {
            app: look.app,
            host: look.host,
            back: look.back,
            on_this_computer: look.on_this_computer,
            program: place.into(),
            trouble,
            level: level(Some(look.level)).into(),
            name: look.name,
            ..Default::default()
        })
    }

    async fn connect_app(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ConnectAppRequest>,
    ) -> ServiceResult<pb::ConnectAppResponse> {
        let r = r.to_owned_message();
        let limits: Vec<_> = r.limit.as_option().cloned().into_iter().collect();
        let wanted = wanted(&r.name, r.until.as_option(), &limits)?;
        let (browser, issuer) = self.place(&ctx)?;
        let which = (browser.as_str(), r.request.as_str(), issuer.as_str());
        let address = self.service.connect(&owner(&ctx)?, which, wanted).await;
        Response::ok(pb::ConnectAppResponse {
            address: address.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn refuse_app(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RefuseAppRequest>,
    ) -> ServiceResult<pb::RefuseAppResponse> {
        let (browser, issuer) = self.place(&ctx)?;
        let which = (browser.as_str(), r.request, issuer.as_str());
        let address = self.service.refuse(&owner(&ctx)?, which).await;
        Response::ok(pb::RefuseAppResponse {
            address: address.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn list_keys_of(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ListKeysOfRequest>,
    ) -> ServiceResult<pb::ListKeysOfResponse> {
        use pb::list_keys_of_request::Of;
        let (admin, r) = (admin(&ctx)?, r.to_owned_message());
        let owned = |(k, name): (Key, String)| pb::OwnedKey {
            key: key(&k).into(),
            owner_id: k.data().owner.to_string(),
            owner_name: name,
            ..Default::default()
        };
        let all = match &r.of {
            Some(Of::AccountId(person)) => {
                let person: Uuid = id(person)?;
                let all = self.service.of_person(admin, person).await;
                all.map(|all| all.into_iter().map(|k| (k, String::new())).collect())
            }
            Some(Of::ProgramId(program)) => self.service.of_program(admin, program).await,
            None => Ok(vec![]),
        };
        let all: Vec<_> = all.map_err(to_connect)?;
        Response::ok(pb::ListKeysOfResponse {
            keys: all.into_iter().map(owned).collect(),
            ..Default::default()
        })
    }

    async fn end_key_of(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::EndKeyOfRequest>,
    ) -> ServiceResult<pb::EndKeyOfResponse> {
        let done = self.service.end_for(admin(&ctx)?, id(r.id)?).await;
        done.map_err(to_connect)?;
        Response::ok(pb::EndKeyOfResponse::default())
    }
}
