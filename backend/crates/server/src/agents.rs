//! Agents and the apps that connect themselves, as they come over HTTP
//! (specs/006-machines-and-agents/contracts/http.md), and what the module
//! `agent` wants to know from the others: the programs, and how to reach people.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Extension, Router};
use idp_core::agent::{
    About, Action, Asking, Failure, Level, Place, Post, Programs, Redeeming, Service, Tokens,
};
use idp_core::kernel::{Actor, Clock, Error, Kind, Result, TenantId, Time, Uuid, async_trait};
use idp_core::notification::{self, Waiting, Waits};
use idp_core::permission::{self, Program, RoleName};
use idp_core::provider::{self, Params, Problem, Site, Visitor};
use idp_core::{account, agent};
use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::provider::http::{
    Caller, answer, bearer, broken, cached, call, go, no_token, read, refused, write,
};

/// How idp is called towards apps: below the address that signs people in, so
/// that neither side ever takes the tokens of the other.
const ISSUER: &str = "/agents";
const ABOUT: &str = "/.well-known/oauth-authorization-server/agents";
const AUTHORIZE: &str = "/agents/authorize";
const TOKEN: &str = "/agents/token";
const REVOKE: &str = "/agents/revoke";
const WISH: &str = "/agents/wish";

/// Bytes of a wish at most.
const MAX_WISH: usize = 8 << 10;
/// Of a question of an app, in the address.
const MAX_QUERY: usize = 8 << 10;

pub fn issuer(site: &Site) -> String {
    format!("{}{ISSUER}", site.issuer)
}

/// Where apps send people. Needs a [`Site`] and a [`Visitor`].
pub fn for_browsers(agents: Arc<Service>) -> Router {
    Router::new()
        .route(AUTHORIZE, get(authorize))
        .with_state(agents)
}

/// Needs a [`Site`] and a [`Caller`].
pub fn for_apps(agents: Arc<Service>) -> Router {
    Router::new()
        .route(ABOUT, get(about))
        .route(TOKEN, post(token))
        .route(REVOKE, post(revoke))
        .route(WISH, post(wish))
        .with_state(agents)
}

async fn about(Extension(site): Extension<Site>) -> Response {
    let at = |path: &str| format!("{}{path}", site.issuer);
    cached(&json!({
        "issuer": issuer(&site),
        "authorization_endpoint": at(AUTHORIZE),
        "token_endpoint": at(TOKEN),
        "revocation_endpoint": at(REVOKE),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "revocation_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": ["read", "change"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
    }))
}

fn asking(params: &Params) -> std::result::Result<Asking, Problem> {
    let text = |name| Ok(params.get(name)?.unwrap_or_default().to_owned());
    Ok(Asking {
        client: text("client_id")?,
        redirect: text("redirect_uri")?,
        response_type: text("response_type")?,
        challenge: text("code_challenge")?,
        challenge_method: text("code_challenge_method")?,
        state: params.get("state")?.map(str::to_owned),
        scope: text("scope")?,
        resource: text("resource")?,
    })
}

/// Nothing is written down and nothing fetched before somebody has signed in.
async fn authorize(
    State(agents): State<Arc<Service>>,
    Extension(site): Extension<Site>,
    Extension(who): Extension<Visitor>,
    req: Request,
) -> Response {
    let unreadable = || go("/problem?reason=unreadable");
    let query = req.uri().query().unwrap_or_default();
    if query.len() > MAX_QUERY {
        return unreadable();
    }
    if who.login.is_none() {
        let next = format!("{AUTHORIZE}?{query}");
        return go(&format!("/signin?{}", write([("next", next.as_str())])));
    }
    let Ok(asking) = asking(&read(query.as_bytes())) else {
        return unreadable();
    };
    match agents.begin(site.tenant, &who.browser, asking).await {
        Ok(Some(reference)) => {
            let request = write([("request", reference.as_str())]);
            go(&format!("/connect?{request}"))
        }
        Ok(None) => unreadable(),
        Err(e) => broken(&e),
    }
}

/// What a program would be told is wrong, an app is told in the same way.
fn failure(f: Failure) -> provider::Failure {
    match f {
        Failure::Trouble(t) => provider::Failure::Problem(Problem {
            code: t.code,
            text: t.text,
        }),
        Failure::Fault(e) => provider::Failure::Fault(e),
    }
}

async fn token(
    State(agents): State<Arc<Service>>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    req: Request,
) -> Response {
    let done = async {
        let params = call(address.clone(), req).await?.params;
        let needed = |name| -> std::result::Result<&str, Problem> {
            params.get(name)?.ok_or(Problem {
                code: "invalid_request",
                text: "a parameter is missing",
            })
        };
        let (client, resource) = (needed("client_id")?, params.get("resource")?);
        let tokens = match needed("grant_type")? {
            "authorization_code" => {
                let redeeming = Redeeming {
                    client,
                    code: needed("code")?,
                    redirect: params.get("redirect_uri")?,
                    verifier: needed("code_verifier")?,
                    resource,
                };
                agents.redeem(site.tenant, &address, redeeming).await
            }
            "refresh_token" => {
                let with = (client, needed("refresh_token")?, resource);
                agents.refresh(site.tenant, &address, with).await
            }
            _ => {
                return Err(provider::Failure::Problem(Problem {
                    code: "unsupported_grant_type",
                    text: "grant_type is authorization_code or refresh_token",
                }));
            }
        };
        tokens.map_err(failure)
    };
    done.await.map_or_else(refused, |t| given(&t))
}

fn given(t: &Tokens) -> Response {
    let body = json!({
        "access_token": t.access,
        "token_type": "Bearer",
        "expires_in": t.access_length.whole_seconds(),
        "refresh_token": t.refresh,
        "scope": t.scope.join(" "),
    });
    answer(StatusCode::OK, &body)
}

async fn revoke(
    State(agents): State<Arc<Service>>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    req: Request,
) -> Response {
    let done = async {
        let params = call(address.clone(), req).await?.params;
        if let Some(token) = params.get("token")? {
            agents.revoke(site.tenant, &address, token).await?;
        }
        Ok(answer(StatusCode::OK, &json!({})))
    };
    done.await.unwrap_or_else(refused)
}

#[derive(Deserialize)]
struct Wanted {
    /// One of the two.
    program: Option<String>,
    resource: Option<String>,
    action: String,
    why: String,
}

/// What a refusal of a wish is in HTTP. The text is for the agent.
fn no(e: Error) -> Response {
    let (status, word) = match e.kind() {
        Some(Kind::Invalid) => (StatusCode::BAD_REQUEST, "invalid_request"),
        Some(Kind::Forbidden) => (StatusCode::FORBIDDEN, "refused"),
        Some(Kind::NotFound) => (StatusCode::NOT_FOUND, "unknown"),
        Some(Kind::Exists) => (StatusCode::CONFLICT, "has_it"),
        Some(Kind::Exhausted) => (StatusCode::TOO_MANY_REQUESTS, "too_many"),
        _ => return broken(&e),
    };
    let body = json!({ "error": word, "error_description": e.to_string() });
    answer(status, &body)
}

/// The only thing that a key can do here: ask its owner for more.
async fn wish(
    State(agents): State<Arc<Service>>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return no_token("Bearer");
    };
    let key = match agents.holder(site.tenant, token).await {
        Ok(Some(key)) => key,
        Ok(None) => return no_token("Bearer error=\"invalid_token\""),
        Err(e) => return broken(&e),
    };
    let body = to_bytes(req.into_body(), MAX_WISH).await.ok();
    let read: Option<Wanted> = body.and_then(|b| serde_json::from_slice(&b).ok());
    let read = read.as_ref().and_then(|w| match (&w.program, &w.resource) {
        (Some(id), None) => Some((About::Id(id), w)),
        (None, Some(address)) => Some((About::Address(address), w)),
        _ => None,
    });
    let Some((about, Wanted { action, why, .. })) = read else {
        let body = json!({
            "error": "invalid_request",
            "error_description": "the body is JSON with program or resource, action and why",
        });
        return answer(StatusCode::BAD_REQUEST, &body);
    };
    match agents.wish(&key, &address, (about, action, why)).await {
        Ok(()) => answer(StatusCode::ACCEPTED, &json!({})),
        Err(e) => no(e),
    }
}

/// The programs in which keys work.
pub struct Places {
    pub rights: Arc<permission::Service>,
    pub provider: Arc<provider::Service>,
    pub now: Clock,
}

#[async_trait]
impl Programs for Places {
    async fn places(&self, t: TenantId, person: Uuid) -> Result<Vec<Place>> {
        let (state, now) = (self.rights.state(t).await?, (self.now)());
        let clients = self.provider.store.clients(t).await?;
        let helping = state.people.iter().filter(|p| p.admin && p.open);
        let help: Vec<String> = helping.map(|p| p.name.clone()).collect();
        let place = |r: permission::Results| {
            let p = state.program(&r.program).ok().filter(|p| p.knows_keys())?;
            let client = clients.iter().map(|c| c.data()).find(|c| c.id == p.id)?;
            let origins = client.redirects.iter().filter_map(|a| Url::parse(a).ok());
            let origins = origins.filter(|a| matches!(a.scheme(), "http" | "https"));
            Some(Place {
                id: p.id.clone(),
                name: p.name.clone(),
                icon: client.icon.clone(),
                origins: origins.map(|a| a.origin().ascii_serialization()).collect(),
                actions: actions(p, &r, now),
                help: help.clone(),
            })
        };
        Ok(state
            .results(&person.into(), now)
            .into_iter()
            .filter_map(place)
            .collect())
    }
}

fn actions(p: &Program, r: &permission::Results, now: Time) -> Vec<Action> {
    let roles = roles(p, now);
    let all = p.catalogue.accepted().into_iter().flat_map(|m| &m.actions);
    let action = |a: &permission::Action| Action {
        name: a.name.clone(),
        title: a.title.clone(),
        level: match a.level {
            permission::Level::Read => Some(Level::Read),
            permission::Level::Change => Some(Level::Change),
            permission::Level::Manage => None,
        },
        // A key cannot show that it is somebody.
        for_keys: !a.person_only && a.proof.is_none(),
        mine: r.actions.contains(&a.name),
        roles: roles
            .iter()
            .filter(|(_, all)| all.contains(&a.name))
            .map(|(title, _)| title.clone())
            .collect(),
    };
    all.map(action).collect()
}

/// The titles of the roles of a program, and what each contains.
fn roles(p: &Program, now: Time) -> Vec<(String, BTreeSet<String>)> {
    let its = p.catalogue.accepted().into_iter().flat_map(|m| &m.roles);
    let its = its.map(|r| RoleName::Program(r.name.clone()));
    let own = p.own_roles.iter().filter(|r| r.gone_at.is_none());
    let own = own.map(|r| RoleName::Own(r.id));
    let named = |role: RoleName| {
        let title = p.role_title(&role)?.to_owned();
        Some((title, p.role_actions(&role, now)))
    };
    its.chain(own).filter_map(named).collect()
}

/// The wishes of agents, on top of the list of their owner until they have an
/// answer. The service of the agents comes later: it needs the accounts, and
/// they need whoever tells people something.
#[derive(Default)]
pub struct Wishes(pub OnceLock<Arc<agent::Service>>);

#[async_trait]
impl Waits for Wishes {
    async fn waiting(&self, who: Actor) -> Result<Vec<Waiting>> {
        let Some(agents) = self.0.get() else {
            return Ok(vec![]);
        };
        let all = agents.open_wishes(who.tenant, who.id).await?;
        // Never why: these are words of the agent, and nobody has checked them.
        let waiting = |w: agent::Open| Waiting {
            id: w.wish.id,
            kind: notification::Kind::Asks,
            title: format!("{} asks you for something", w.key),
            text: format!("It would like to do this in {}: {}.", w.program, w.action),
            target: "/account#keys".into(),
            at: w.wish.asked_at,
        };
        Ok(all.into_iter().map(waiting).collect())
    }
}

/// Writes to the owners of keys.
pub struct Owners(pub Arc<account::Service>);

#[async_trait]
impl Post for Owners {
    async fn tell(&self, t: TenantId, owner: Uuid, news: agent::News) {
        let news = match news {
            agent::News::Made(name) => account::News::KeyMade(name),
            agent::News::Widened(name) => account::News::KeyWidened(name),
            agent::News::NewSecret(name) => account::News::KeyRenewed(name),
            agent::News::Connected(name, host) => account::News::AppConnected(name, host),
            agent::News::Wishes(name) => account::News::KeyWishes(name),
            agent::News::CutOff(name) => account::News::AppCutOff(name),
        };
        if let Err(e) = self.0.tell_person(t, owner, news).await {
            tracing::error!(error = %e, "somebody was not told about a key");
        }
    }
}
