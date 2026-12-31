//! Serves everything about accounts, and checks who makes a call.

use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use connectrpc::interceptor::{Next, RequestHead, UnaryRequest, UnaryResponse};
use connectrpc::{
    ConnectError, ErrorCode, Interceptor, RequestContext, Response, ServiceRequest, ServiceResult,
};
use http::{HeaderMap, header};
use idp_api::v1 as pb;
use idp_core::account::{
    Allowed, Arrived, Client, Entered, Listed, Newcomer, SESSION_LENGTH, Service, SignedIn, Site,
    State, With,
};
use idp_core::kernel::{Admin, Kind, Result, TenantId, refusal};
use tokio::time::Instant;

use crate::access::{self, Access};
use crate::rpcx::{self, Weigher, admin, id, ids, time, to_connect};

/// Says which browser it is. It stays after signing out: attempts belong to
/// it, and accounts that were signed in to with it know it.
const BROWSER: &str = "idp_browser";
/// The session.
const SESSION: &str = "idp_session";

/// Browsers keep a cookie for 400 days at most.
const BROWSER_LENGTH: i64 = 400 * 24 * 60 * 60;
/// A refused sign-in is answered at a multiple of this after it came. Much
/// longer than one takes, also on a small machine.
const BEAT: Duration = Duration::from_millis(500);
/// Of what a browser calls itself, enough to know it again.
const MAX_BROWSER: usize = 300;

#[derive(Clone)]
pub struct Handler {
    pub service: Arc<Service>,
    pub plain_http: bool,
    pub trust_proxy: bool,
    /// Whether there is an inbox for reports; the page asks with `GetMe`.
    pub may_report: bool,
}

/// A browser at one of the pages that programs send it to.
pub struct Visit {
    /// Says which browser it is.
    pub browser: String,
    /// The cookie that says so, if it had none.
    pub new_cookie: Option<String>,
    pub address: String,
    pub me: Option<SignedIn>,
}

/// How often a call is weighed until rights stay as they are for a moment. Every
/// new account changes them, so five were too few while many people joined.
const TRIES: usize = 20;

/// Lets a call through only for whom `access.rs` names.
pub struct Guard {
    pub accounts: Handler,
    pub weigher: Arc<dyn Weigher>,
}

#[connectrpc::async_trait]
impl Interceptor for Guard {
    async fn intercept_head(
        &self,
        head: &mut RequestHead<'_>,
    ) -> std::result::Result<(), ConnectError> {
        let access = match access::of(head.path()) {
            Some(Access::Public) => return Ok(()),
            Some(access) => access,
            None => return Err(ConnectError::unimplemented("there is no such call")),
        };
        let tenant = site(head.extensions())?.tenant;
        let client = self
            .accounts
            .client(head.headers(), head.peer_addr().map(|a| a.ip()));
        let token = self
            .accounts
            .cookie(head.headers(), SESSION)
            .unwrap_or_default();
        let service = &self.accounts.service;
        let me = match access::BY_ITSELF.contains(&head.path()) {
            true => service.recognise(tenant, token).await,
            false => service.authenticate(tenant, token, &client).await,
        };
        let me = me.map_err(to_connect)?;
        if matches!(access, Access::Admin | Access::Weighed) {
            let admin = self
                .accounts
                .service
                .admin(&me, &client)
                .map_err(to_connect)?;
            head.extensions_mut().insert(admin);
        }
        head.extensions_mut().insert(me.actor());
        head.extensions_mut().insert(me.origin(&client));
        head.extensions_mut().insert(rpcx::Stands {
            at: client.address.parse().ok(),
            signed_in_at: me.session.signed_in_at,
            strength: crate::strength(&me.session),
            proved: me.proved(crate::now()),
        });
        head.extensions_mut().insert(me);
        Ok(())
    }

    /// Weighs what may change rights, and asks for the confirmation of an act.
    /// Both are about the whole call and therefore need its content.
    async fn intercept_unary(
        &self,
        mut req: UnaryRequest,
        next: Next<'_>,
    ) -> std::result::Result<UnaryResponse, ConnectError> {
        let path = req.ctx.path().unwrap_or_default().to_owned();
        match access::of(&path) {
            Some(Access::Act) => {
                let admin = self.confirmed(&path, &req).await?;
                req.ctx.extensions_mut().insert(admin);
                next.run(req).await
            }
            Some(Access::Weighed) => self.weighed(&path, req, next).await,
            _ => next.run(req).await,
        }
    }
}

impl Guard {
    /// The administrator who has confirmed this very call.
    async fn confirmed(
        &self,
        path: &str,
        req: &UnaryRequest,
    ) -> std::result::Result<Admin, ConnectError> {
        let what = format!("{path} {}", STANDARD.encode(req.payload.encoded()?));
        let number = req.ctx.header(rpcx::ACT).and_then(|v| v.to_str().ok());
        let number = number.map(id).transpose()?;
        let (me, client) = (me(&req.ctx)?, self.accounts.client_of(&req.ctx));
        let allowed = &self.accounts.service;
        let allowed = allowed.admin_for(me, &what, number, &client).await;
        match allowed.map_err(to_connect)? {
            Allowed::Now(admin) => Ok(admin),
            Allowed::After(act) => Err(rpcx::after(act)),
        }
    }

    /// Lets a call through for the state of rights for which it was weighed. If
    /// they change in between, and nobody has read the effect, it is weighed
    /// again.
    async fn weighed(
        &self,
        path: &str,
        mut req: UnaryRequest,
        next: Next<'_>,
    ) -> std::result::Result<UnaryResponse, ConnectError> {
        let tenant = site(req.ctx.extensions())?.tenant;
        // It is confirmed once, however often it is weighed.
        let mut confirmed = None;
        for left in (0..TRIES).rev() {
            let weighed = self.weigher.weigh(tenant, path, &req.payload).await?;
            if weighed.confirm && confirmed.is_none() {
                confirmed = Some(self.confirmed(path, &req).await?);
            }
            let by = match &confirmed {
                Some(admin) => admin,
                None => admin(&req.ctx)?,
            };
            let by = Admin {
                seen: Some(weighed.seen),
                ..by.clone()
            };
            let again = (left > 0 && !weighed.read).then(|| req.try_clone());
            let again = again.transpose()?;
            req.ctx.extensions_mut().insert(by);
            match (next.clone().run(req).await, again) {
                (Err(e), Some(again)) if e.code == ErrorCode::Aborted => req = again,
                (done, _) => return done,
            }
        }
        Err(wiring("that was weighed too often"))
    }
}

/// Whom the call is for (`lib.rs` finds it by the host).
fn site(extensions: &http::Extensions) -> std::result::Result<&Site, ConnectError> {
    extensions.get().ok_or_else(|| wiring("without a tenant"))
}

fn me(ctx: &RequestContext) -> std::result::Result<&SignedIn, ConnectError> {
    let me = ctx.extensions().get();
    me.ok_or_else(|| wiring("without a session"))
}

/// Something that the parts before the handler should not have let through.
fn wiring(what: &str) -> ConnectError {
    tracing::error!("call {what}");
    ConnectError::internal("internal error")
}

/// Waits for the next beat. An account that exists costs a few queries more
/// than one that does not, and nobody shall be able to measure that (T10).
pub async fn on_the_beat(since: Instant) {
    let beats = since.elapsed().div_duration_f64(BEAT).floor() + 1.0;
    tokio::time::sleep_until(since + BEAT.mul_f64(beats)).await;
}

/// What counts as one place for the limits: an IPv4 address, or the /64 that
/// an IPv6 customer has to themselves.
fn network(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => {
            let [a, b, c, d, ..] = ip.segments();
            format!("{}/64", Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
    }
}

/// Where somebody sits, by the address and what the browser calls itself.
pub fn client(ip: Option<IpAddr>, browser: Option<&str>) -> Client {
    let browser = browser.unwrap_or_default().chars();
    Client {
        address: ip.map_or(String::new(), |ip| ip.to_canonical().to_string()),
        network: ip.map_or(String::new(), network),
        browser: browser.take(MAX_BROWSER).collect(),
    }
}

impl Handler {
    /// `__Host-` keeps other subdomains from setting it, and needs HTTPS.
    fn cookie_name(&self, name: &str) -> String {
        let prefix = if self.plain_http { "" } else { "__Host-" };
        format!("{prefix}{name}")
    }

    fn cookie<'h>(&self, headers: &'h HeaderMap, name: &str) -> Option<&'h str> {
        let name = self.cookie_name(name);
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .find_map(|(n, value)| (n == name).then_some(value))
            .filter(|value| !value.is_empty())
    }

    fn set_cookie(&self, name: &str, value: &str, max_age: i64) -> String {
        let name = self.cookie_name(name);
        let secure = if self.plain_http { "" } else { "; Secure" };
        format!("{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}")
    }

    pub fn client(&self, headers: &HeaderMap, peer: Option<IpAddr>) -> Client {
        // The last entry is the proxy's; earlier ones come from the client.
        let last = headers
            .get_all("x-forwarded-for")
            .iter()
            .next_back()
            .filter(|_| self.trust_proxy)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse().ok());
        let ip: Option<IpAddr> = last.or(peer);
        let browser = headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok());
        client(ip, browser)
    }

    /// Who comes with a request that is not a call of the API.
    pub async fn visit(
        &self,
        headers: &HeaderMap,
        peer: Option<IpAddr>,
        t: TenantId,
    ) -> Result<Visit> {
        let client = self.client(headers, peer);
        let me = match self.cookie(headers, SESSION) {
            Some(token) => match self.service.authenticate(t, token, &client).await {
                Err(e) if e.kind() == Some(Kind::Unauthenticated) => None,
                me => Some(me?),
            },
            None => None,
        };
        let (browser, new_cookie) = if let Some(token) = self.cookie(headers, BROWSER) {
            (token.to_owned(), None)
        } else {
            let token = self.service.new_browser();
            let cookie = self.set_cookie(BROWSER, &token, BROWSER_LENGTH);
            (token, Some(cookie))
        };
        Ok(Visit {
            browser,
            new_cookie,
            address: client.address,
            me,
        })
    }

    /// The token that says which browser it is, if it has one.
    pub fn browser_of<'h>(&self, headers: &'h HeaderMap) -> Option<&'h str> {
        self.cookie(headers, BROWSER)
    }

    /// Where a request comes from.
    pub fn address(&self, headers: &HeaderMap, peer: Option<IpAddr>) -> String {
        self.client(headers, peer).address
    }

    fn client_of(&self, ctx: &RequestContext) -> Client {
        self.client(ctx.headers(), ctx.peer_addr().map(|a| a.ip()))
    }

    /// The browser of a call that belongs to an attempt.
    fn browser<'c>(&self, ctx: &'c RequestContext) -> std::result::Result<&'c str, ConnectError> {
        self.cookie(ctx.headers(), BROWSER).ok_or_else(|| {
            to_connect(refusal(
                Kind::Precondition,
                "your browser did not send the cookie of this page; allow cookies for it and load it again",
            ))
        })
    }

    fn signed_in<T>(&self, answer: T, token: &str) -> Response<T> {
        let cookie = self.set_cookie(SESSION, token, SESSION_LENGTH.whole_seconds());
        Response::new(answer).with_header(header::SET_COOKIE, cookie)
    }

    async fn upstreams(&self, t: TenantId) -> std::result::Result<Vec<pb::Upstream>, ConnectError> {
        let all = self.service.upstreams(t).await.map_err(to_connect)?;
        let all = all.into_iter().map(|(id, name)| pb::Upstream {
            id: id.to_string(),
            name,
            ..Default::default()
        });
        Ok(all.collect())
    }
}

fn missing(app: bool, passkey: bool) -> pb::Missing {
    pb::Missing {
        app,
        passkey,
        ..Default::default()
    }
}

async fn slow_refusal<T>(since: Instant, done: Result<T>) -> std::result::Result<T, ConnectError> {
    if done.is_err() {
        on_the_beat(since).await;
    }
    done.map_err(to_connect)
}

impl pb::SignInService for Handler {
    async fn begin_attempt(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::BeginAttemptRequest>,
    ) -> ServiceResult<pb::BeginAttemptResponse> {
        let site = site(ctx.extensions())?;
        let browser = self.cookie(ctx.headers(), BROWSER);
        let begun = self.service.begin(site.tenant, browser).await;
        let (attempt, new) = begun.map_err(to_connect)?;
        let upstreams = self.upstreams(site.tenant).await?;
        let answer = Response::new(pb::BeginAttemptResponse {
            attempt: attempt.id.to_string(),
            expires_at: time(attempt.expires_at).into(),
            tenant_name: site.name.clone(),
            open_sign_up: site.open_sign_up,
            upstreams,
            ..Default::default()
        });
        Ok(match new {
            Some(token) => {
                let cookie = self.set_cookie(BROWSER, &token, BROWSER_LENGTH);
                answer.with_header(header::SET_COOKIE, cookie)
            }
            None => answer,
        })
    }

    async fn try_password(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::TryPasswordRequest>,
    ) -> ServiceResult<pb::TryPasswordResponse> {
        let (start, client) = (Instant::now(), self.client_of(&ctx));
        let done = self.service.try_password(
            site(ctx.extensions())?.tenant,
            (id(r.attempt)?, self.browser(&ctx)?),
            (r.email, r.password),
            self.cookie(ctx.headers(), SESSION),
            &client,
        );
        match slow_refusal(start, done.await).await? {
            Entered::In(token) => Ok(self.signed_in(pb::TryPasswordResponse::default(), &token)),
            Entered::Missing { app, passkey } => Response::ok(pb::TryPasswordResponse {
                missing: missing(app, passkey).into(),
                ..Default::default()
            }),
        }
    }

    async fn ask_upstream(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskUpstreamRequest>,
    ) -> ServiceResult<pb::AskUpstreamResponse> {
        let (site, who) = (
            site(ctx.extensions())?,
            (id(r.attempt)?, self.browser(&ctx)?),
        );
        let address = self.service.ask_upstream(site, who, id(r.upstream)?).await;
        Response::ok(pb::AskUpstreamResponse {
            address: address.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn try_upstream(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::TryUpstreamRequest>,
    ) -> ServiceResult<pb::TryUpstreamResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.try_upstream(
            site(ctx.extensions())?,
            (id(r.attempt)?, self.browser(&ctx)?),
            r.code,
            self.cookie(ctx.headers(), SESSION),
            &client,
        );
        let mut answer = pb::TryUpstreamResponse::default();
        match done.await.map_err(to_connect)? {
            Arrived::Known(Entered::In(token)) => return Ok(self.signed_in(answer, &token)),
            Arrived::Known(Entered::Missing { app, passkey }) => {
                answer.missing = missing(app, passkey).into();
            }
            Arrived::Stranger(s) => {
                answer.stranger = pb::Stranger {
                    name: s.name,
                    email: s.email,
                    certain: s.certain,
                    may_join: s.may_join,
                    ..Default::default()
                }
                .into();
            }
        }
        Response::ok(answer)
    }

    async fn try_code(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::TryCodeRequest>,
    ) -> ServiceResult<pb::TryCodeResponse> {
        let (start, client) = (Instant::now(), self.client_of(&ctx));
        let done = self.service.try_code(
            site(ctx.extensions())?.tenant,
            (id(r.attempt)?, self.browser(&ctx)?),
            r.code,
            self.cookie(ctx.headers(), SESSION),
            &client,
        );
        let token = slow_refusal(start, done.await).await?;
        Ok(self.signed_in(pb::TryCodeResponse::default(), &token))
    }

    async fn ask_passkey(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskPasskeyRequest>,
    ) -> ServiceResult<pb::AskPasskeyResponse> {
        let site = site(ctx.extensions())?;
        let who = (id(r.attempt)?, self.browser(&ctx)?);
        let options = self.service.ask_passkey(site.tenant, who, site).await;
        Response::ok(pb::AskPasskeyResponse {
            options: options.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn try_passkey(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::TryPasskeyRequest>,
    ) -> ServiceResult<pb::TryPasskeyResponse> {
        let (start, client) = (Instant::now(), self.client_of(&ctx));
        let site = site(ctx.extensions())?;
        let done = self.service.try_passkey(
            site.tenant,
            (id(r.attempt)?, self.browser(&ctx)?),
            (site, r.answer),
            self.cookie(ctx.headers(), SESSION),
            &client,
        );
        let token = slow_refusal(start, done.await).await?;
        Ok(self.signed_in(pb::TryPasskeyResponse::default(), &token))
    }

    async fn try_emergency_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::TryEmergencyLinkRequest>,
    ) -> ServiceResult<pb::TryEmergencyLinkResponse> {
        let (start, client) = (Instant::now(), self.client_of(&ctx));
        let done = self.service.try_emergency_link(
            site(ctx.extensions())?.tenant,
            (id(r.attempt)?, self.browser(&ctx)?),
            r.token,
            self.cookie(ctx.headers(), SESSION),
            &client,
        );
        let token = slow_refusal(start, done.await).await?;
        Ok(self.signed_in(pb::TryEmergencyLinkResponse::default(), &token))
    }

    async fn sign_out(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::SignOutRequest>,
    ) -> ServiceResult<pb::SignOutResponse> {
        if let Some(token) = self.cookie(ctx.headers(), SESSION) {
            let tenant = site(ctx.extensions())?.tenant;
            let client = self.client_of(&ctx);
            let done = self.service.sign_out(tenant, token, &client);
            done.await.map_err(to_connect)?;
        }
        Ok(Response::new(pb::SignOutResponse::default())
            .with_header(header::SET_COOKIE, self.set_cookie(SESSION, "", 0)))
    }
}

impl pb::MeService for Handler {
    async fn stop_my_reset(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::StopMyResetRequest>,
    ) -> ServiceResult<pb::StopMyResetResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.stop_my_reset(me(&ctx)?, &client).await;
        done.map_err(to_connect)?;
        Response::ok(pb::StopMyResetResponse::default())
    }

    async fn leave(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::LeaveRequest>,
    ) -> ServiceResult<pb::LeaveResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.remove_me(me(&ctx)?, &client).await;
        done.map_err(to_connect)?;
        Ok(Response::new(pb::LeaveResponse::default())
            .with_header(header::SET_COOKIE, self.set_cookie(SESSION, "", 0)))
    }

    async fn get_me(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetMeRequest>,
    ) -> ServiceResult<pb::GetMeResponse> {
        let account = &me(&ctx)?.account;
        Response::ok(pb::GetMeResponse {
            me: pb::Me {
                id: account.data().id.to_string(),
                email: account.email().to_owned(),
                name: account.data().name.clone(),
                admin: account.data().admin,
                reset_at: account.data().reset_at.map(time).into(),
                created_at: time(account.data().created_at).into(),
                may_report: self.may_report,
                language: account.data().language.clone().unwrap_or_default(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
    }

    async fn set_name(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetNameRequest>,
    ) -> ServiceResult<pb::SetNameResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.rename(me(&ctx)?, r.name, &client).await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetNameResponse::default())
    }

    async fn set_language(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetLanguageRequest>,
    ) -> ServiceResult<pb::SetLanguageResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.set_language(me(&ctx)?, r.language, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetLanguageResponse::default())
    }

    async fn get_photo(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetPhotoRequest>,
    ) -> ServiceResult<pb::GetPhotoResponse> {
        let photo = self.service.photo(me(&ctx)?).await.map_err(to_connect)?;
        Response::ok(pb::GetPhotoResponse {
            photo: photo.unwrap_or_default(),
            ..Default::default()
        })
    }

    async fn set_photo(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetPhotoRequest>,
    ) -> ServiceResult<pb::SetPhotoResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.set_photo(me(&ctx)?, r.photo, &client).await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetPhotoResponse::default())
    }

    async fn list_sessions(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListSessionsRequest>,
    ) -> ServiceResult<pb::ListSessionsResponse> {
        let me = me(&ctx)?;
        let sessions = self.service.sessions(me).await.map_err(to_connect)?;
        let sessions = sessions.into_iter().map(|s| pb::Session {
            id: s.id.to_string(),
            current: s.id == me.session.id,
            browser: s.browser,
            address: s.address,
            created_at: time(s.created_at).into(),
            used_at: time(s.used_at).into(),
            typed_in: s.only_for.unwrap_or_default(),
            ..Default::default()
        });
        Response::ok(pb::ListSessionsResponse {
            sessions: sessions.collect(),
            ..Default::default()
        })
    }

    async fn end_session(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::EndSessionRequest>,
    ) -> ServiceResult<pb::EndSessionResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.end_session(me(&ctx)?, id(r.id)?, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::EndSessionResponse::default())
    }

    async fn end_other_sessions(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::EndOtherSessionsRequest>,
    ) -> ServiceResult<pb::EndOtherSessionsResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.end_others(me(&ctx)?, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::EndOtherSessionsResponse::default())
    }
}

impl pb::FactorService for Handler {
    async fn get_factors(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::GetFactorsRequest>,
    ) -> ServiceResult<pb::GetFactorsResponse> {
        let a = me(&ctx)?.account.data();
        let upstreams = self.upstreams(a.tenant).await?;
        let links = a.links.iter().map(|l| {
            let upstream = l.upstream.to_string();
            let known = upstreams.iter().find(|u| u.id == upstream);
            pb::Link {
                id: l.id.to_string(),
                // Whoever runs idp may have taken it away.
                name: known.map_or_else(|| "Another service".into(), |u| u.name.clone()),
                shown: l.shown.clone(),
                created_at: time(l.created_at).into(),
                upstream,
                ..Default::default()
            }
        });
        let links = links.collect();
        let passkeys = a.passkeys.iter().map(|p| pb::Passkey {
            id: p.id.to_string(),
            name: p.name.clone(),
            created_at: time(p.created_at).into(),
            used_at: p.used_at.map(time).into(),
            ..Default::default()
        });
        Response::ok(pb::GetFactorsResponse {
            factors: pb::Factors {
                password_set_at: a.password_set_at.map(time).into(),
                passkeys: passkeys.collect(),
                app_added_at: a.app.as_ref().map(|app| time(app.added_at)).into(),
                recovery_codes_left: i32::try_from(a.recovery.len()).unwrap_or(i32::MAX),
                links,
                upstreams,
                only_here: a.only_here,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
    }

    async fn set_password(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetPasswordRequest>,
    ) -> ServiceResult<pb::SetPasswordResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.set_password(me(&ctx)?, r.password, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetPasswordResponse::default())
    }

    async fn remove_password(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::RemovePasswordRequest>,
    ) -> ServiceResult<pb::RemovePasswordResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.remove_password(me(&ctx)?, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::RemovePasswordResponse::default())
    }

    async fn set_only_here(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetOnlyHereRequest>,
    ) -> ServiceResult<pb::SetOnlyHereResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.set_only_here(me(&ctx)?, r.only_here, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetOnlyHereResponse::default())
    }

    async fn ask_new_passkey(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::AskNewPasskeyRequest>,
    ) -> ServiceResult<pb::AskNewPasskeyResponse> {
        let site = site(ctx.extensions())?;
        let asked = self.service.ask_new_passkey(me(&ctx)?, site).await;
        let (question, options) = asked.map_err(to_connect)?;
        Response::ok(pb::AskNewPasskeyResponse {
            question: question.to_string(),
            options,
            ..Default::default()
        })
    }

    async fn add_passkey(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddPasskeyRequest>,
    ) -> ServiceResult<pb::AddPasskeyResponse> {
        let (site, client) = (site(ctx.extensions())?, self.client_of(&ctx));
        let answer = (id(r.question)?, r.answer);
        let done = self
            .service
            .add_passkey(me(&ctx)?, site, answer, r.name, &client);
        Response::ok(pb::AddPasskeyResponse {
            recovery_codes: done.await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn rename_passkey(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RenamePasskeyRequest>,
    ) -> ServiceResult<pb::RenamePasskeyResponse> {
        let client = self.client_of(&ctx);
        let done = self
            .service
            .rename_passkey(me(&ctx)?, id(r.id)?, r.name, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::RenamePasskeyResponse::default())
    }

    async fn remove_passkey(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemovePasskeyRequest>,
    ) -> ServiceResult<pb::RemovePasskeyResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.remove_passkey(me(&ctx)?, id(r.id)?, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::RemovePasskeyResponse::default())
    }

    async fn ask_new_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskNewLinkRequest>,
    ) -> ServiceResult<pb::AskNewLinkResponse> {
        let (me, site) = (me(&ctx)?, site(ctx.extensions())?);
        let asked = self.service.ask_link(me, site, id(r.upstream)?).await;
        Response::ok(pb::AskNewLinkResponse {
            address: asked.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn add_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddLinkRequest>,
    ) -> ServiceResult<pb::AddLinkResponse> {
        let (client, site) = (self.client_of(&ctx), site(ctx.extensions())?);
        let answer = (id(r.question)?, r.code);
        let done = self.service.add_link(me(&ctx)?, site, answer, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::AddLinkResponse::default())
    }

    async fn remove_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveLinkRequest>,
    ) -> ServiceResult<pb::RemoveLinkResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.remove_link(me(&ctx)?, id(r.id)?, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::RemoveLinkResponse::default())
    }

    async fn new_app(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::NewAppRequest>,
    ) -> ServiceResult<pb::NewAppResponse> {
        let new = self.service.new_app(me(&ctx)?, site(ctx.extensions())?);
        let new = new.map_err(to_connect)?;
        Response::ok(pb::NewAppResponse {
            secret: new.secret,
            address: new.address,
            ..Default::default()
        })
    }

    async fn add_app(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddAppRequest>,
    ) -> ServiceResult<pb::AddAppResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.add_app(me(&ctx)?, (r.secret, r.code), &client);
        Response::ok(pb::AddAppResponse {
            recovery_codes: done.await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn remove_app(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::RemoveAppRequest>,
    ) -> ServiceResult<pb::RemoveAppResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.remove_app(me(&ctx)?, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::RemoveAppResponse::default())
    }

    async fn new_recovery_codes(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::NewRecoveryCodesRequest>,
    ) -> ServiceResult<pb::NewRecoveryCodesResponse> {
        let client = self.client_of(&ctx);
        let done = self.service.new_recovery_codes(me(&ctx)?, &client);
        Response::ok(pb::NewRecoveryCodesResponse {
            recovery_codes: done.await.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn ask_act(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskActRequest>,
    ) -> ServiceResult<pb::AskActResponse> {
        let site = site(ctx.extensions())?;
        let asked = self.service.ask_act(me(&ctx)?, site, id(r.act)?).await;
        Response::ok(pb::AskActResponse {
            options: asked.map_err(to_connect)?,
            ..Default::default()
        })
    }

    async fn confirm_act(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ConfirmActRequest>,
    ) -> ServiceResult<pb::ConfirmActResponse> {
        use pb::__buffa::view::oneof::confirm_act_request::Proof;
        let (me, client, act) = (me(&ctx)?, self.client_of(&ctx), id(r.act)?);
        let done = match r.proof {
            Some(Proof::Answer(answer)) => {
                let site = site(ctx.extensions())?;
                let answer = (act, answer);
                self.service
                    .confirm_with_passkey(me, site, answer, &client)
                    .await
            }
            Some(Proof::Code(code)) => {
                self.service
                    .confirm_with_code(me, (act, code), &client)
                    .await
            }
            None => Err(refusal(Kind::Invalid, "the passkey or the code is missing")),
        };
        done.map_err(to_connect)?;
        Response::ok(pb::ConfirmActResponse::default())
    }
}

fn listed(p: Listed) -> pb::Person {
    pb::Person {
        id: p.id.to_string(),
        name: p.name,
        email: p.email,
        username: p.username.unwrap_or_default(),
        suspended: p.state == State::Suspended,
        leaving: p.state == State::Leaving,
        admin: p.admin,
        protected: p.protected,
        group_ids: p.groups.iter().map(ToString::to_string).collect(),
        seen_at: p.seen_at.map(time).into(),
        ..Default::default()
    }
}

impl pb::JoinService for Handler {
    async fn look_at_invitation(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::LookAtInvitationRequest>,
    ) -> ServiceResult<pb::LookAtInvitationResponse> {
        let site = site(ctx.extensions())?;
        let found = self.service.invitation(site.tenant, r.token).await;
        Response::ok(pb::LookAtInvitationResponse {
            tenant_name: site.name.clone(),
            email: found.map_err(to_connect)?.email,
            ..Default::default()
        })
    }

    async fn ask_join_code(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskJoinCodeRequest>,
    ) -> ServiceResult<pb::AskJoinCodeResponse> {
        let who = match r.token {
            "" => Newcomer::Stranger(r.email),
            token => Newcomer::Invited(token),
        };
        let (site, client) = (site(ctx.extensions())?, self.client_of(&ctx));
        let code = self.service.ask_to_join(site, who, &client).await;
        Response::ok(pb::AskJoinCodeResponse {
            code_id: code.map_err(to_connect)?.to_string(),
            ..Default::default()
        })
    }

    async fn check_join_code(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::CheckJoinCodeRequest>,
    ) -> ServiceResult<pb::CheckJoinCodeResponse> {
        let (tenant, sent) = (site(ctx.extensions())?.tenant, (id(r.code_id)?, r.code));
        let done = self.service.check_join_code(tenant, sent).await;
        done.map_err(to_connect)?;
        Response::ok(pb::CheckJoinCodeResponse::default())
    }

    async fn join(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::JoinRequest>,
    ) -> ServiceResult<pb::JoinResponse> {
        let (site, client) = (site(ctx.extensions())?, self.client_of(&ctx));
        let sent = match r.code_id {
            "" => None,
            code_id => Some((id(code_id)?, r.code)),
        };
        let with = match r.attempt {
            "" => With::Password(r.password),
            attempt => {
                let who = (id(attempt)?, self.browser(&ctx)?);
                With::Upstream(who, self.cookie(ctx.headers(), SESSION))
            }
        };
        let done = self.service.join(site, sent, (r.name, with), &client).await;
        let joined = done.map_err(to_connect)?;
        let answer = pb::JoinResponse {
            email: joined.email,
            ..Default::default()
        };
        match joined.token {
            Some(token) => Ok(self.signed_in(answer, &token)),
            None => Response::ok(answer),
        }
    }
}

impl pb::RecoveryService for Handler {
    async fn ask_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskLinkRequest>,
    ) -> ServiceResult<pb::AskLinkResponse> {
        let (start, client) = (Instant::now(), self.client_of(&ctx));
        let site = site(ctx.extensions())?;
        let done = self.service.ask_way_back(site, r.email, &client).await;
        // Whether there was a mail to write shows in the time, too.
        on_the_beat(start).await;
        done.map_err(to_connect)?;
        Response::ok(pb::AskLinkResponse::default())
    }

    async fn look_at_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::LookAtLinkRequest>,
    ) -> ServiceResult<pb::LookAtLinkResponse> {
        let tenant = site(ctx.extensions())?.tenant;
        let way = self.service.look_at_link(tenant, r.token).await;
        let way = way.map_err(to_connect)?;
        Response::ok(pb::LookAtLinkResponse {
            email: way.email,
            needs_code: way.needs_code,
            ..Default::default()
        })
    }

    async fn set_password_by_link(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetPasswordByLinkRequest>,
    ) -> ServiceResult<pb::SetPasswordByLinkResponse> {
        let (tenant, client) = (site(ctx.extensions())?.tenant, self.client_of(&ctx));
        let with = (r.token, r.code);
        let done = self.service.come_back(tenant, with, r.password, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetPasswordByLinkResponse::default())
    }
}

impl pb::AddressService for Handler {
    async fn list_addresses(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListAddressesRequest>,
    ) -> ServiceResult<pb::ListAddressesResponse> {
        let account = &me(&ctx)?.account;
        let mails = account.reader().address;
        let addresses = account.data().emails.iter().map(|e| pb::Address {
            id: e.id.to_string(),
            email: e.email.clone(),
            primary: e.primary,
            mails: e.recovery_until.is_none() && e.email == mails,
            recovery_until: e.recovery_until.map(time).into(),
            ..Default::default()
        });
        Response::ok(pb::ListAddressesResponse {
            addresses: addresses.collect(),
            ..Default::default()
        })
    }

    async fn ask_address(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AskAddressRequest>,
    ) -> ServiceResult<pb::AskAddressResponse> {
        let (site, client) = (site(ctx.extensions())?, self.client_of(&ctx));
        let code = self.service.ask_address(me(&ctx)?, site, r.email, &client);
        Response::ok(pb::AskAddressResponse {
            code_id: code.await.map_err(to_connect)?.to_string(),
            ..Default::default()
        })
    }

    async fn confirm_address(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ConfirmAddressRequest>,
    ) -> ServiceResult<pb::ConfirmAddressResponse> {
        let (code, client) = ((id(r.code_id)?, r.code), self.client_of(&ctx));
        let done = self.service.confirm_address(me(&ctx)?, code, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::ConfirmAddressResponse::default())
    }

    async fn set_primary_address(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetPrimaryAddressRequest>,
    ) -> ServiceResult<pb::SetPrimaryAddressResponse> {
        let (which, client) = (id(r.id)?, self.client_of(&ctx));
        let done = self.service.set_primary_address(me(&ctx)?, which, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetPrimaryAddressResponse::default())
    }

    async fn set_mail_address(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetMailAddressRequest>,
    ) -> ServiceResult<pb::SetMailAddressResponse> {
        let (which, client) = (id(r.id)?, self.client_of(&ctx));
        let done = self.service.set_mail_address(me(&ctx)?, which, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetMailAddressResponse::default())
    }

    async fn set_program_address(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetProgramAddressRequest>,
    ) -> ServiceResult<pb::SetProgramAddressResponse> {
        let which = Some(r.address_id).filter(|id| !id.is_empty());
        let (which, client) = (which.map(id).transpose()?, self.client_of(&ctx));
        let me = me(&ctx)?;
        let done = self
            .service
            .set_program_address(me, r.program_id, which, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::SetProgramAddressResponse::default())
    }

    async fn use_address_everywhere(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::UseAddressEverywhereRequest>,
    ) -> ServiceResult<pb::UseAddressEverywhereResponse> {
        let (which, client) = (id(r.id)?, self.client_of(&ctx));
        let me = me(&ctx)?;
        let done = self.service.use_address_everywhere(me, which, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::UseAddressEverywhereResponse::default())
    }

    async fn remove_address(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveAddressRequest>,
    ) -> ServiceResult<pb::RemoveAddressResponse> {
        let (which, client) = (id(r.id)?, self.client_of(&ctx));
        let done = self.service.remove_address(me(&ctx)?, which, &client);
        done.await.map_err(to_connect)?;
        Response::ok(pb::RemoveAddressResponse::default())
    }
}

impl pb::PeopleService for Handler {
    async fn list_people(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ListPeopleRequest>,
    ) -> ServiceResult<pb::ListPeopleResponse> {
        let found = self.service.people(admin(&ctx)?.tenant, r.search).await;
        let (people, more) = found.map_err(to_connect)?;
        Response::ok(pb::ListPeopleResponse {
            people: people.into_iter().map(listed).collect(),
            more,
            ..Default::default()
        })
    }

    async fn get_person(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::GetPersonRequest>,
    ) -> ServiceResult<pb::GetPersonResponse> {
        let found = self.service.person(admin(&ctx)?.tenant, id(r.id)?).await;
        let person = found.map_err(to_connect)?;
        let a = person.data();
        Response::ok(pb::GetPersonResponse {
            person: listed(Listed {
                id: a.id,
                name: a.name.clone(),
                email: person.email().to_owned(),
                username: a.username.clone(),
                state: a.state,
                admin: a.admin,
                protected: person.protected(),
                groups: a.groups.clone(),
                seen_at: None,
            })
            .into(),
            version: a.version,
            emails: a.emails.iter().map(|e| e.email.clone()).collect(),
            created_at: time(a.created_at).into(),
            password_set_at: a.password_set_at.map(time).into(),
            passkeys: i32::try_from(a.passkeys.len()).unwrap_or(i32::MAX),
            app: a.app.is_some(),
            recovery_codes_left: i32::try_from(a.recovery.len()).unwrap_or(i32::MAX),
            leaving_since: a.leaving_since.map(time).into(),
            reset_at: a.reset_at.map(time).into(),
            ..Default::default()
        })
    }

    async fn plan_reset(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::PlanResetRequest>,
    ) -> ServiceResult<pb::PlanResetResponse> {
        let by = admin(&ctx)?;
        let who = (id(r.id)?, r.version);
        let done = self
            .service
            .plan_reset(by.tenant, &by.origin(), who, r.email)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::PlanResetResponse::default())
    }

    async fn stop_reset(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::StopResetRequest>,
    ) -> ServiceResult<pb::StopResetResponse> {
        let (by, who) = (admin(&ctx)?, id(r.id)?);
        let done = self.service.stop_reset(by.tenant, &by.origin(), who).await;
        done.map_err(to_connect)?;
        Response::ok(pb::StopResetResponse::default())
    }

    async fn remove_person(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemovePersonRequest>,
    ) -> ServiceResult<pb::RemovePersonResponse> {
        let (by, who) = (admin(&ctx)?, id(r.id)?);
        let done = self
            .service
            .remove_person(by.tenant, &by.origin(), who)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::RemovePersonResponse::default())
    }

    async fn bring_back_person(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::BringBackPersonRequest>,
    ) -> ServiceResult<pb::BringBackPersonResponse> {
        let (by, who) = (admin(&ctx)?, id(r.id)?);
        let done = self.service.bring_back(by.tenant, &by.origin(), who).await;
        done.map_err(to_connect)?;
        Response::ok(pb::BringBackPersonResponse::default())
    }

    async fn invite(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::InviteRequest>,
    ) -> ServiceResult<pb::InviteResponse> {
        let (by, groups) = (admin(&ctx)?, ids(r.group_ids.iter().copied())?);
        let site = site(ctx.extensions())?;
        let done = self
            .service
            .invite(site, &by.origin(), r.email, groups)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::InviteResponse::default())
    }

    async fn list_invitations(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListInvitationsRequest>,
    ) -> ServiceResult<pb::ListInvitationsResponse> {
        let all = self.service.invitations(admin(&ctx)?.tenant).await;
        let all = all.map_err(to_connect)?.into_iter();
        let invitations = all.map(|i| pb::Invitation {
            id: i.id.to_string(),
            email: i.email,
            group_ids: i.groups.iter().map(ToString::to_string).collect(),
            created_at: time(i.created_at).into(),
            expires_at: time(i.expires_at).into(),
            ..Default::default()
        });
        Response::ok(pb::ListInvitationsResponse {
            invitations: invitations.collect(),
            ..Default::default()
        })
    }

    async fn withdraw_invitation(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::WithdrawInvitationRequest>,
    ) -> ServiceResult<pb::WithdrawInvitationResponse> {
        let (by, which) = (admin(&ctx)?, id(r.id)?);
        let done = self.service.withdraw(by.tenant, &by.origin(), which).await;
        done.map_err(to_connect)?;
        Response::ok(pb::WithdrawInvitationResponse::default())
    }

    async fn suspend_person(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SuspendPersonRequest>,
    ) -> ServiceResult<pb::SuspendPersonResponse> {
        let by = admin(&ctx)?;
        let done = self
            .service
            .suspend(by.tenant, &by.origin(), id(r.id)?)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::SuspendPersonResponse::default())
    }

    async fn resume_person(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::ResumePersonRequest>,
    ) -> ServiceResult<pb::ResumePersonResponse> {
        let by = admin(&ctx)?;
        let done = self
            .service
            .resume(by.tenant, &by.origin(), id(r.id)?)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::ResumePersonResponse::default())
    }

    async fn unlock_password(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::UnlockPasswordRequest>,
    ) -> ServiceResult<pb::UnlockPasswordResponse> {
        let (by, who) = (admin(&ctx)?, id(r.id)?);
        let done = self
            .service
            .unlock_password(by.tenant, &by.origin(), who)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::UnlockPasswordResponse::default())
    }

    async fn set_username(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetUsernameRequest>,
    ) -> ServiceResult<pb::SetUsernameResponse> {
        let (by, who) = (admin(&ctx)?, (id(r.id)?, r.version));
        let done = self
            .service
            .set_username(by.tenant, &by.origin(), who, r.username)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetUsernameResponse::default())
    }

    async fn set_groups(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetGroupsRequest>,
    ) -> ServiceResult<pb::SetGroupsResponse> {
        let (by, who) = (admin(&ctx)?, (id(r.id)?, r.version));
        let groups = ids(r.group_ids.iter().copied())?;
        let done = self
            .service
            .set_groups(by.tenant, &by.origin(), who, groups)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetGroupsResponse::default())
    }

    async fn set_admin(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::SetAdminRequest>,
    ) -> ServiceResult<pb::SetAdminResponse> {
        let (by, who) = (admin(&ctx)?, (id(r.id)?, r.version));
        let done = self
            .service
            .set_admin(by.tenant, &by.origin(), who, r.admin)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::SetAdminResponse::default())
    }

    async fn list_groups(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListGroupsRequest>,
    ) -> ServiceResult<pb::ListGroupsResponse> {
        let groups = self.service.groups(admin(&ctx)?.tenant).await;
        let groups = groups.map_err(to_connect)?.into_iter();
        let groups = groups.map(|(g, members)| pb::Group {
            id: g.id.to_string(),
            name: g.name,
            members,
            ..Default::default()
        });
        Response::ok(pb::ListGroupsResponse {
            groups: groups.collect(),
            ..Default::default()
        })
    }

    async fn add_group(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::AddGroupRequest>,
    ) -> ServiceResult<pb::AddGroupResponse> {
        let by = admin(&ctx)?;
        let added = self
            .service
            .add_group(by.tenant, &by.origin(), r.name)
            .await;
        Response::ok(pb::AddGroupResponse {
            id: added.map_err(to_connect)?.id.to_string(),
            ..Default::default()
        })
    }

    async fn rename_group(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RenameGroupRequest>,
    ) -> ServiceResult<pb::RenameGroupResponse> {
        let (by, group) = (admin(&ctx)?, id(r.id)?);
        let done = self
            .service
            .rename_group(by.tenant, &by.origin(), group, r.name)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::RenameGroupResponse::default())
    }

    async fn remove_group(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::RemoveGroupRequest>,
    ) -> ServiceResult<pb::RemoveGroupResponse> {
        let (by, group) = (admin(&ctx)?, id(r.id)?);
        let done = self
            .service
            .remove_group(by.tenant, &by.origin(), group)
            .await;
        done.map_err(to_connect)?;
        Response::ok(pb::RemoveGroupResponse::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn refusals_come_on_the_beat() {
        for (took, answered) in [(0, 500), (60, 500), (499, 500), (500, 1000), (1400, 1500)] {
            let start = Instant::now();
            tokio::time::advance(Duration::from_millis(took)).await;
            on_the_beat(start).await;
            assert_eq!(start.elapsed().as_millis(), answered, "{took}");
        }
    }

    #[test]
    fn one_place_is_an_address_or_half_of_one() {
        for (ip, expected) in [
            ("192.0.2.7", "192.0.2.7"),
            ("::ffff:192.0.2.7", "192.0.2.7"),
            ("2001:db8:1:2:3:4:5:6", "2001:db8:1:2::/64"),
            ("2001:db8:1:2::9", "2001:db8:1:2::/64"),
            ("2001:db8:1:3::9", "2001:db8:1:3::/64"),
        ] {
            assert_eq!(network(ip.parse().unwrap()), expected);
        }
    }
}
