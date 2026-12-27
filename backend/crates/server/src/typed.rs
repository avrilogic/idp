//! Address and password typed in a program instead of here, and the password
//! changed there (specs/003-accounts-from-services/contracts/http.md). Modules
//! do not know each other: the program is checked by one, the person by another.

use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use axum::{Extension, Router};
use idp_core::account::{self, Client, Place};
use idp_core::kernel::{Error, Kind, Origin};
use idp_core::provider::{self, Failure, Login, Params, Problem, Site};
use serde_json::json;
use tokio::time::Instant;

use crate::account::rpc::{client, on_the_beat};
use crate::inside::Inside;
use crate::provider::http::{Caller, answer, call, refused};
use crate::rights::not_here;
use crate::{strength, ways};

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &[CHALLENGE, PASSWORD];

pub const CHALLENGE: &str = "/oauth/challenge";
pub const PASSWORD: &str = "/oauth/password";

#[derive(Clone)]
pub struct Handler {
    pub provider: Arc<provider::Service>,
    pub accounts: Arc<account::Service>,
    /// In development also at the public address.
    pub everywhere: bool,
}

/// Needs a [`Site`] and a [`Caller`].
pub fn router(h: Handler) -> Router {
    Router::new()
        .route(CHALLENGE, post(challenge))
        .route(PASSWORD, post(password))
        .with_state(h)
}

fn wrong(code: &'static str, text: &'static str) -> Failure {
    Failure::Problem(Problem { code, text })
}

fn need<'p>(params: &'p Params, name: &str, text: &'static str) -> Result<&'p str, Failure> {
    params
        .get(name)?
        .ok_or_else(|| wrong("invalid_request", text))
}

/// Whose password it is, as the program tells it. It could lie: that is why
/// wrong ones count for the program and the account as well (T19).
fn who(params: &Params) -> Result<Client, Failure> {
    let text = "client_ip is missing: the address of the browser";
    let ip = need(params, "client_ip", text)?.parse::<IpAddr>();
    let ip = ip.map_err(|_| wrong("invalid_request", "client_ip is no address"))?;
    Ok(client(Some(ip), params.get("user_agent")?))
}

/// What a refusal of the core is for a program.
fn no(e: Error) -> Response {
    let one = |status, code: &str| answer(status, &json!({ "error": code }));
    match e.kind() {
        Some(Kind::Unauthenticated) => one(StatusCode::BAD_REQUEST, "access_denied"),
        Some(Kind::Exhausted) => one(StatusCode::TOO_MANY_REQUESTS, "slow_down"),
        Some(Kind::Invalid) => answer(
            StatusCode::BAD_REQUEST,
            &json!({ "error": "weak_password", "error_description": e.to_string() }),
        ),
        // Changed in another place just now.
        Some(Kind::Conflict) => one(StatusCode::BAD_REQUEST, "invalid_grant"),
        _ => refused(Failure::Fault(e)),
    }
}

async fn challenge(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    inside: Option<Extension<Inside>>,
    req: Request,
) -> Response {
    if let Some(res) = not_here(h.everywhere, inside.as_ref()) {
        return res;
    }
    let start = Instant::now();
    let done = async {
        let c = call(address, req).await?;
        let typing = h.provider.typing(&site, &c.from, c.params.clone()).await?;
        let client = who(&c.params)?;
        let email = need(&c.params, "username", "username is missing")?;
        let password = need(&c.params, "password", "password is missing")?;
        let program = typing.client().data();
        let place = Place {
            id: &program.id,
            name: &program.name,
        };
        let t = site.tenant;
        let typed = h
            .accounts
            .type_password(t, place, (email, password), &client);
        let me = match typed.await {
            Ok(me) => me,
            Err(e) => return Ok(no(e)),
        };
        if let Some(me) = me {
            let s = &me.session;
            let login = Login {
                account: s.account,
                session: s.id,
                signed_in_at: s.signed_in_at,
                acr: strength(s).to_owned(),
                amr: ways(s),
            };
            let code = h.provider.typed(&site, &typing, &login, &client.address);
            if let Some(code) = code.await? {
                let body = json!({ "authorization_code": code });
                return Ok(answer(StatusCode::OK, &body));
            }
            // Not allowed there: the page tells them so.
            let origin = Origin::person(s.account, &client.address);
            let ended = h.accounts.end_session_of(t, s.account, s.id, &origin);
            ended.await?;
        }
        let kept = h.provider.typed_to_web(&site, typing, email).await?;
        let body = json!({
            "error": "redirect_to_web",
            "request_uri": kept.0,
            "expires_in": kept.1.whole_seconds(),
        });
        Ok(answer(StatusCode::BAD_REQUEST, &body))
    };
    let res = done.await.unwrap_or_else(refused);
    if res.status() != StatusCode::OK {
        on_the_beat(start).await;
    }
    res
}

async fn password(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    inside: Option<Extension<Inside>>,
    req: Request,
) -> Response {
    if let Some(res) = not_here(h.everywhere, inside.as_ref()) {
        return res;
    }
    let start = Instant::now();
    let done = async {
        let c = call(address, req).await?;
        let (program, account, session) = h.provider.changing(&site, &c.from, &c.params).await?;
        let client = who(&c.params)?;
        let current = need(&c.params, "current_password", "current_password is missing")?;
        let new = need(&c.params, "new_password", "new_password is missing")?;
        let place = Place {
            id: &program.data().id,
            name: &program.data().name,
        };
        let changed = h.accounts.change_password_there(
            site.tenant,
            place,
            (account, session),
            (current, new),
            &client,
        );
        Ok(match changed.await {
            Ok(true) => answer(StatusCode::OK, &json!({})),
            Ok(false) => {
                let location = format!("{}/account", site.issuer);
                let body = json!({ "error": "redirect_to_web", "location": location });
                answer(StatusCode::BAD_REQUEST, &body)
            }
            Err(e) => no(e),
        })
    };
    let res = done.await.unwrap_or_else(refused);
    if res.status() != StatusCode::OK {
        on_the_beat(start).await;
    }
    res
}
